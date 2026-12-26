//! What the app is handed to open, by the Finder, `open` or the terminal command: folders, files and the command's
//! calls that wait for tabs to close or compare two files (E564).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_core::lane::READS;
use ide_core::settings::State;
use ide_ui_common::disk;
use ide_window_model::calls::Reply;
use ide_window_model::calls::request::{self, Request, Wanted};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::command_line::calls_folder;
use crate::editor::Comparison;
use crate::window::{self, AppContext, TabId, WindowController, open_project_from};

/// What the app was handed to open, as the disk knows it.
enum Handed {
    File(HandedFile),
    /// A folder, or nothing that is there.
    Folder(PathBuf),
    /// The files a call of the terminal command waits for.
    Awaited {
        reply: Reply,
        waits: bool,
        files: Vec<HandedFile>,
    },
    /// Two files a call of the terminal command compares.
    Compared {
        call: (Reply, bool, PathBuf),
        files: [PathBuf; 2],
        comparison: Comparison,
    },
    /// A call of the terminal command that heard already why nothing comes of it.
    Answered,
}

struct HandedFile {
    file: PathBuf,
    /// The place that says which window it belongs to: its own, but for one of git's own files that of the command
    /// that asked for it, since a linked worktree keeps those with the repository it came from.
    near: PathBuf,
    /// The folder its window opens unless one shows it: its repository's or, outside one, its own.
    folder: PathBuf,
}

impl HandedFile {
    fn of(file: PathBuf, from: Option<&Path>) -> HandedFile {
        ide_core::main_guard::blocking("where a file belongs");
        let file = file.canonicalize().unwrap_or(file);
        let home = ide_core::paths::home();
        let of_git = file.components().any(|part| part.as_os_str() == ".git");
        let near = match (from, file.file_name()) {
            (Some(from), Some(name)) if of_git => from.canonicalize().unwrap_or_else(|_| from.to_path_buf()).join(name),
            _ => file.clone(),
        };
        let folder = splat_git::find(&near)
            .map(|repository| repository.work_tree().to_path_buf())
            .filter(|root| *root != home)
            .or_else(|| near.parent().map(Path::to_path_buf))
            .unwrap_or(home);
        HandedFile { file, near, folder }
    }
}

impl Handed {
    fn of(path: PathBuf) -> Handed {
        ide_core::main_guard::blocking("looking at what the app was handed");
        match request::read(&path, &calls_folder()) {
            Some(Some(request)) => return Handed::asked(request),
            Some(None) => return Handed::Answered,
            None => {}
        }
        if path.is_file() {
            Handed::File(HandedFile::of(path, None))
        } else {
            Handed::Folder(path)
        }
    }

    fn asked(request: Request) -> Handed {
        let Request {
            reply,
            waits,
            from,
            wanted,
        } = request;
        match wanted {
            Wanted::Files(files) => Handed::Awaited {
                reply,
                waits,
                files: files
                    .into_iter()
                    .map(|file| HandedFile::of(file, Some(&from)))
                    .collect(),
            },
            Wanted::Comparison(files) => match Comparison::read(&files[0], &files[1]) {
                Ok(comparison) => Handed::Compared {
                    call: (reply, waits, from),
                    files,
                    comparison,
                },
                Err((file, error)) => {
                    reply.end(1, &format!("{} cannot be read: {error}", file.display()));
                    Handed::Answered
                }
            },
        }
    }
}

/// Opens `paths` handed to the app: a file where its folder shows or in a window of its own, the first folder in place
/// of the one in front and the others in windows of their own.
pub(crate) fn open_paths(cx: &Rc<AppContext>, mtm: MainThreadMarker, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let (back, front) = (cx.back(), window::frontmost(mtm).map(|front| front.id().get()));
    let look = move || paths.into_iter().map(Handed::of).collect();
    disk::asked(
        &READS,
        "opening what the app was handed",
        look,
        move |handed: Vec<Handed>| {
            back.with(|cx| {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let mut target = front.and_then(|id| cx.windows().get(id));
                for handed in handed {
                    match handed {
                        Handed::File(file) => open_file_from(cx, mtm, file, |_, _| {}),
                        Handed::Folder(path) => open_project_from(cx, path, target.take()),
                        Handed::Awaited { reply, waits, files } => open_awaited(cx, mtm, (reply, waits), files),
                        Handed::Compared {
                            call,
                            files,
                            comparison,
                        } => compare(cx, mtm, call, &files, comparison),
                        Handed::Answered => {}
                    }
                }
            });
        },
    );
}

/// Opens `files` for a call of the terminal command, which hears once their tabs are closed.
fn open_awaited(cx: &Rc<AppContext>, mtm: MainThreadMarker, call: (Reply, bool), files: Vec<HandedFile>) {
    let paths: Vec<PathBuf> = files.iter().map(|handed| handed.file.clone()).collect();
    let coming = cx.calls().begin(call.0, call.1, &paths);
    for (handed, coming) in files.into_iter().zip(coming) {
        open_file_from(cx, mtm, handed, move |controller, tab| {
            coming.opened((controller.id(), tab));
        });
    }
}

/// The window whose folder holds `path`.
fn showing(cx: &AppContext, path: &Path) -> Option<Retained<WindowController>> {
    cx.windows().find(|w| {
        let shown = w.folder().project_root().or_else(|| w.folder().project());
        shown.is_some_and(|root| path.starts_with(root))
    })
}

/// Opens the file `handed` to the app, as by Finder or `open`: in the window whose folder holds it, else in a new
/// window of its folder. `then` runs with its tab once that is there, and is let go of when none comes.
fn open_file_from(
    cx: &Rc<AppContext>,
    mtm: MainThreadMarker,
    handed: HandedFile,
    then: impl FnOnce(&WindowController, TabId) + 'static,
) {
    let HandedFile { file, near, folder } = handed;
    if let Some(controller) = showing(cx, &near) {
        controller
            .folder()
            .when_ready(move |controller| show_file(controller, &file, then));
        return;
    }
    note_recent(&folder);
    let listed = folder.clone();
    crate::server_workspaces::ensure(cx, &listed, move |cx| {
        WindowController::open(cx, mtm, Some(folder))
            .folder()
            .when_ready(move |controller| show_file(controller, &file, then));
    });
}

/// Opens `file` in `controller` and gives it the keyboard; `then` runs with its tab once that is there.
fn show_file(controller: &WindowController, file: &Path, then: impl FnOnce(&WindowController, TabId) + 'static) {
    controller.tabs().open_file(file);
    controller.bring_to_front();
    let key = crate::editor::tab_key(file);
    if let Some(tab) = controller.tabs().with_key(&key) {
        then(controller, tab);
    } else {
        let (back, window) = (controller.context().back(), controller.id().get());
        crate::editor::with_opened(controller.context().editor(), controller, file, move |_| {
            back.with(|cx| {
                if let Some(controller) = cx.windows().get(window)
                    && let Some(tab) = controller.tabs().with_key(&key)
                {
                    then(&controller, tab);
                }
            });
        });
    }
    // A file opened at launch may be a restored tab whose editor comes later; typing goes to it once it is there.
    crate::editor::with_opened(controller.context().editor(), controller, file, |view| {
        if let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
    });
}

/// Shows the comparison `comparison` of `files` in the window of the folder that holds one of them or `from`, else in
/// the one in front; the call ends as failed when no tab came of it.
fn compare(
    cx: &Rc<AppContext>,
    mtm: MainThreadMarker,
    request: (Reply, bool, PathBuf),
    files: &[PathBuf; 2],
    comparison: Comparison,
) {
    let (reply, waits, from) = request;
    let coming = cx.calls().begin(reply, waits, &files[1..]).pop();
    let [old, new] = files;
    let controller = [new, old, &from]
        .into_iter()
        .find_map(|near| showing(cx, near))
        .or_else(|| window::frontmost_in(cx, mtm))
        .unwrap_or_else(|| WindowController::open(cx, mtm, None));
    controller.folder().when_ready(move |controller| {
        let tab = comparison.show(controller.context().editor(), controller);
        controller.bring_to_front();
        if let Some((coming, tab)) = coming.zip(tab) {
            coming.opened((controller.id(), tab));
        }
    });
}

/// Puts `folder` first in the recent folders.
fn note_recent(folder: &Path) {
    if let Err(error) = State::load_user().note_recent(folder) {
        ide_core::diag::report("noting a recent folder", error);
    }
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;

    use super::*;

    #[test]
    fn a_file_belongs_to_its_repository_and_one_of_git_s_own_to_the_caller_s() {
        let dir = scratch("handed");
        let (main, linked) = (dir.join("main"), dir.join("linked"));
        std::fs::create_dir_all(main.join(".git/worktrees/linked")).unwrap();
        std::fs::create_dir_all(main.join("src")).unwrap();
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let message = main.join(".git/worktrees/linked/COMMIT_EDITMSG");
        let source = main.join("src/a.rs");
        for file in [&message, &source] {
            std::fs::write(file, "").unwrap();
        }
        assert_eq!(HandedFile::of(message.clone(), Some(&linked)).folder, linked);
        assert_eq!(
            HandedFile::of(message, Some(&linked)).near,
            linked.join("COMMIT_EDITMSG")
        );
        let handed = HandedFile::of(source.clone(), Some(&linked));
        assert_eq!((handed.near, handed.file), (source.clone(), source));
    }
}

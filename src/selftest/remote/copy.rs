//! The second part of the `remote` scenario (phase 16, stage 2): once the workspace connected again, its folder here
//! fills with the read-only copy of the files there (E207, E210), and the file list, the editor, the search with its
//! replacing (E211), Open Quickly and the preview tab work on it, while nothing of it runs on this Mac; then the writes
//! (`writes`), Git on the server (`git`) and the language servers on the copy (`servers`).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ide_document::ReadOnly;
use ide_ui_remote::Remote;
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

use super::{CONNECT, SCENARIO};
use crate::selftest::helpers::{wait_until, wait_within};
use crate::selftest::{check, finish, give_up};
use crate::window::{self, Panel, WindowController, search_selftest as search};

/// How long the search and Open Quickly may take over the copy.
const FIND: Duration = Duration::from_secs(20);

/// Checks the copy of `remote`'s workspace, which `controller` shows, then ends the scenario.
pub(super) fn run(controller: Retained<WindowController>, remote: Rc<Remote>) {
    let mirror = remote.mirror();
    wait_within(
        CONNECT,
        move || !mirror.is_empty(),
        move |ok| {
            check(
                "the copy of the files there fills",
                ok,
                format!("{} files in {}", remote.mirror().len(), remote.base.display()),
            );
            offered(&controller);
            let files = text_files(&remote.base);
            let Some(first) = files.first().cloned() else {
                return give_up(SCENARIO, "the copy holds a text file");
            };
            read_only(&first);
            controller.activate_panel(Panel::Files);
            let tree = controller.clone();
            wait_until(
                move || tree.tree_rows() > 0,
                move |shown| {
                    check(
                        "the file list shows the copy",
                        shown,
                        controller.tree_rows().to_string(),
                    );
                    opened(controller, remote, files);
                },
            );
        },
    );
}

/// The panels and commands a remote workspace offers on its copy, and those it still greys.
fn offered(controller: &WindowController) {
    let symbols = window::enabled_symbols(controller);
    let wanted = [
        Panel::Workspaces,
        Panel::Files,
        Panel::Search,
        Panel::Agents,
        Panel::Git,
        Panel::Tests,
        Panel::Containers,
        Panel::Ci,
    ];
    check(
        "the files, search, agents, Git and the tools are offered, the Leitstand greyed with the reason",
        wanted.iter().all(|panel| symbols.contains(panel))
            && !symbols.contains(&Panel::Leitstand)
            && controller
                .symbol_tip(Panel::Leitstand)
                .0
                .is_some_and(|tip| tip.contains(crate::remote::unavailable())),
        format!("{symbols:?}, {:?}", controller.symbol_tip(Panel::Leitstand).0),
    );
    let item = NSMenuItem::new(controller.mtm());
    // SAFETY: The menu item outlives the call; Quick Open's action takes the sender.
    unsafe { item.setAction(Some(objc2::sel!(ideQuickOpen:))) };
    // SAFETY: The window controller answers validateMenuItem: with a bool for the item, which lives for the call.
    let quick_open: bool = unsafe { objc2::msg_send![controller, validateMenuItem: &*item] };
    check("Open Quickly works on the copy", quick_open, "");
}

/// That the file `path` of the copy can be read but not written or run, and carries its mode there.
fn read_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path).map(|meta| meta.permissions().mode() & 0o777);
    check(
        "a file of the copy is read-only and not executable here, its mode there kept beside it",
        mode.as_ref().is_ok_and(|mode| *mode == 0o444) && ide_core::copy_mark::mode(path).is_some(),
        format!("{mode:?}, there {:?}", ide_core::copy_mark::mode(path)),
    );
    let written = std::fs::OpenOptions::new().append(true).open(path);
    check(
        "nothing else can write it",
        written.is_err(),
        path.display().to_string(),
    );
}

/// Opens the first of `files` in an editor, which lets the user change it where the file there may be written (E211).
fn opened(controller: Retained<WindowController>, remote: Rc<Remote>, files: Vec<PathBuf>) {
    let first = files[0].clone();
    controller.open_file(&first);
    let (probe, wanted) = (controller.clone(), first.clone());
    wait_until(
        move || editor_of(&probe, &wanted).is_some(),
        move |shown| {
            let reason = editor_of(&controller, &first).and_then(|editor| editor.document().read_only());
            let writable_there = ide_core::copy_mark::writable_there(&first);
            check(
                "the editor opens a file of the copy for changing, read-only only where the file there is",
                shown
                    && match writable_there {
                        Some(true) => reason.is_none(),
                        _ => reason == Some(ReadOnly::ProtectedThere),
                    },
                format!("{} {reason:?}, writable there {writable_there:?}", first.display()),
            );
            searched(controller, remote, files);
        },
    );
}

/// The project search finds a word of the first of `files` in the copy, and offers replacing there.
fn searched(controller: Retained<WindowController>, remote: Rc<Remote>, files: Vec<PathBuf>) {
    let Some(panel) = controller.search_panel() else {
        return give_up(SCENARIO, "the remote workspace has a search panel");
    };
    let word = std::fs::read_to_string(&files[0]).ok().and_then(|text| word_of(&text));
    let Some(word) = word else {
        check(
            "a word to search for in the copy",
            false,
            files[0].display().to_string(),
        );
        return quick(controller, remote, files);
    };
    controller.activate_panel(Panel::Search);
    search::type_query(&panel, &word);
    let relative = relative(&remote.base, &files[0]);
    let probe = panel.clone();
    wait_within(
        FIND,
        move || search::seen(&probe).settled,
        move |_| {
            let seen = search::seen(&panel);
            check(
                "the search finds a word of the file in the copy",
                seen.files.iter().any(|(file, _)| *file == relative),
                format!("{word:?} in {relative}: {:?}", seen.files),
            );
            let chevron = search::replace_chevron(&panel);
            check(
                "replacing is offered in the copy",
                chevron.is_some_and(|button| button.isEnabled()),
                "",
            );
            quick(controller, remote, files);
        },
    );
}

/// Open Quickly finds the first of `files` by its name.
fn quick(controller: Retained<WindowController>, remote: Rc<Remote>, files: Vec<PathBuf>) {
    let name = files[0]
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    controller.quick_open_with(&name);
    let (probe, wanted) = (controller.clone(), name.clone());
    wait_within(
        FIND,
        move || probe.quick_open_hits().iter().any(|hit| hit.contains(&wanted)),
        move |found| {
            let hits = controller.quick_open_hits();
            check(
                "Open Quickly finds a file of the copy",
                found,
                format!("{name}: {hits:?}"),
            );
            controller.close_quick_open();
            previewed(controller, remote, files);
        },
    );
}

/// Another file of the copy shows in the preview tab, as a single click in the file list opens it.
fn previewed(controller: Retained<WindowController>, remote: Rc<Remote>, files: Vec<PathBuf>) {
    let other = files.get(1).unwrap_or(&files[0]).clone();
    controller.preview_file(&other);
    let (probe, wanted) = (controller.clone(), other.clone());
    wait_until(
        move || editor_of(&probe, &wanted).is_some(),
        move |shown| {
            check(
                "the preview tab shows a file of the copy",
                shown,
                other.display().to_string(),
            );
            let changed = remote.clone();
            super::writes::run(controller.clone(), changed, move || {
                let versioned = remote.clone();
                let served = controller.clone();
                super::git::run(controller, versioned, move || {
                    let checked = remote.clone();
                    let kept = served.clone();
                    super::servers::run(served, checked, move || {
                        super::checkpoints::run(kept.clone(), remote.clone(), move || {
                            super::tools::run(remote.clone(), move || {
                                super::debug::run(kept, remote.clone(), move || ended(&remote))
                            })
                        });
                    });
                });
            });
        },
    );
}

/// Nothing of the copy ran on this Mac; the scenario ends.
fn ended(remote: &Remote) {
    let mut local = std::process::Command::new("/usr/bin/true");
    local.current_dir(&remote.base);
    let started = ide_process::Supervisor::global().spawn(local, ide_process::Kind::Tool, "true");
    check(
        "the supervisor still starts no program of this Mac in the copy",
        started
            .as_ref()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied),
        format!("{:?}", started.as_ref().err()),
    );
    finish(SCENARIO);
}

/// The editor of the window that shows `path`.
pub(super) fn editor_of(controller: &WindowController, path: &Path) -> Option<Retained<crate::editor::EditorTextView>> {
    crate::editor::editors_of(controller)
        .into_iter()
        .map(|(_, view)| view)
        .find(|view| view.document().path() == Some(path))
}

/// The small text files of the copy at `base`, the shallowest first, at most a few.
fn text_files(base: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![base.to_path_buf()];
    while let Some(folder) = (!folders.is_empty()).then(|| folders.remove(0)) {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        entries.sort();
        for path in entries {
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                folders.push(path);
            } else if meta.is_file()
                && meta.len() < 64 * 1024
                && std::fs::read_to_string(&path).is_ok_and(|text| word_of(&text).is_some())
            {
                found.push(path);
                if found.len() == 2 {
                    return found;
                }
            }
        }
    }
    found
}

/// A word of `text` to search for: letters and digits, at least four of them.
fn word_of(text: &str) -> Option<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .find(|word| word.len() >= 4)
        .map(str::to_string)
}

/// `path` below `base`, as the search names its files.
fn relative(base: &Path, path: &Path) -> String {
    path.strip_prefix(base).unwrap_or(path).to_string_lossy().into_owned()
}

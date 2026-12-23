//! The bar of an editor whose file git left with conflicts (E345): per place our lines, theirs, both or a look at
//! the lines both started from; for a file one side deleted, keeping or deleting it; and at the end marking the file
//! resolved, which saves it, checks that no conflict markers are left and has the Git panel stage it. Only in trusted
//! workspaces on this Mac; each choice is one undo step, and an undo opens its place again.

use std::path::Path;
use std::rc::Rc;

use dispatch2::MainThreadBound;

use ide_document::git_conflict::{Choice, GitConflict, PlaceState, Stages};
use ide_document::merge;
use ide_git::{Conflict, ConflictStages, Policy};
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{Tabs, Trust};
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::NSAlertFirstButtonReturn;
use objc2_foundation::{NSFileManager, NSRange, NSURL};
use splat_i18n::{t, tf};

use super::{EditorTextView, State, refresh, set};
use crate::saving::Outcome;
use crate::update_dirty;
use crate::util::{main_soon, ns};

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

/// A file with git conflicts being resolved in its editor.
pub(crate) struct Resolving {
    kind: Conflict,
    model: GitConflict,
    /// Conflict markers were still in the text when the user last marked the file resolved.
    markers_left: bool,
    /// The place whose choices the bar offers, the one at the caret when it was last looked at.
    offered: Option<usize>,
}

/// Reads the versions git keeps of the file of `view` and shows the bar for its conflicts; nothing outside a trusted
/// workspace, in a remote one, or for a file without conflicts.
pub(crate) fn start(view: &EditorTextView) {
    let (Some(workspace), Some(path)) = (view.workspace(), view.document().path().map(Path::to_path_buf)) else {
        return;
    };
    if !workspace.is_trusted() || ide_ui_git::place(&path).is_remote() {
        return;
    }
    let serial = view.ivars().serial;
    let cx = MainThreadBound::new(Rc::downgrade(view.cx()), view.mtm());
    let job = move || {
        let stages = read(&path);
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            if let Some(cx) = cx.into_inner(mtm).upgrade() {
                arrived(&cx, serial, &path, stages);
            }
        });
    };
    if let Err(error) = crate::util::spawn("ide-git-conflict", job) {
        ide_core::diag::report("reading a file's conflicts", error);
    }
}

fn read(path: &Path) -> Option<ConflictStages> {
    let read = ide_ui_git::git()?
        .discover(path, Policy::Trusted)
        .and_then(|repository| ide_git::conflict_stages(&repository, path));
    match read {
        Ok(stages) => stages,
        Err(ide_git::Error::NotARepository { .. }) => None,
        Err(error) => {
            ide_core::diag::report("reading a file's conflicts", error);
            None
        }
    }
}

fn arrived(cx: &crate::State, serial: EditorSerial, path: &Path, stages: Option<ConflictStages>) {
    let Some(view) = crate::find_editor_in(cx, serial) else {
        return;
    };
    let Some(stages) = stages.filter(|_| view.document().path() == Some(path)) else {
        return;
    };
    if matches!(
        *view.ivars().file.conflict.borrow(),
        Some(State::Changed(_) | State::Removed)
    ) {
        return;
    }
    let text = |bytes: Option<Vec<u8>>| bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let kind = stages.kind;
    let stages = Stages {
        base: text(stages.base),
        ours: text(stages.ours),
        theirs: text(stages.theirs),
    };
    let model = GitConflict::new(stages, &view.document());
    set(
        &view,
        Some(State::Git(Box::new(Resolving {
            kind,
            model,
            markers_left: false,
            offered: None,
        }))),
    );
    go_to_open(&view, 0);
}

/// What the bar says about `resolving` in the editor of the file `name`, and its buttons, the primary one last.
pub(super) fn bar(resolving: &Resolving, name: &str, caret: usize) -> (String, Vec<(&'static str, Sel)>) {
    if resolving.kind.is_deletion() {
        let message = if resolving.kind == Conflict::DeletedByUs {
            tf("„{}“ wurde auf unserer Seite gelöscht und auf ihrer geändert.", &[name])
        } else {
            tf("„{}“ wurde auf ihrer Seite gelöscht und auf unserer geändert.", &[name])
        };
        let buttons = vec![
            (t("Datei löschen"), sel!(ideGitConflictDelete:)),
            (t("Datei behalten"), sel!(ideGitConflictResolved:)),
        ];
        return (message, buttons);
    }
    let model = &resolving.model;
    let open = model.open().count();
    let message = if resolving.markers_left {
        tf("„{}“ enthält noch Konfliktmarken.", &[name])
    } else if open == 0 {
        tf("„{}“: alle Git-Konflikte entschieden", &[name])
    } else if open == 1 {
        tf("„{}“: ein offener Git-Konflikt", &[name])
    } else {
        tf("„{}“: {} offene Git-Konflikte", &[name, &open.to_string()])
    };
    let mut buttons = Vec::new();
    if let Some(place) = model.place_near(caret).and_then(|at| model.places().get(at)) {
        let stages = model.stages();
        if place.base.is_some() {
            buttons.push((t("Basis zeigen"), sel!(ideGitConflictBase:)));
        }
        if stages.ours.is_some() {
            buttons.push((t("Unsere"), sel!(ideGitConflictOurs:)));
        }
        if stages.theirs.is_some() {
            buttons.push((t("Ihre"), sel!(ideGitConflictTheirs:)));
        }
        if stages.ours.is_some() && stages.theirs.is_some() {
            buttons.push((t("Beide"), sel!(ideGitConflictBoth:)));
        }
    }
    buttons.push((t("Als gelöst markieren"), sel!(ideGitConflictResolved:)));
    (message, buttons)
}

/// The selection moved: the bar offers the choices of the place the caret is in now, if that is another one.
pub(crate) fn caret_moved(view: &EditorTextView) {
    let caret = view.selectedRange().location;
    let moved = {
        let Ok(mut state) = view.ivars().file.conflict.try_borrow_mut() else {
            view.once_free(caret_moved);
            return;
        };
        let Some(State::Git(resolving)) = state.as_mut() else {
            return;
        };
        let near = resolving.model.place_near(caret);
        std::mem::replace(&mut resolving.offered, near) != near
    };
    if moved {
        refresh(view);
    }
}

/// Finds the places again after the text changed, as by typing or an undo.
pub(super) fn follow(view: &EditorTextView) {
    let changed = {
        let mut state = view.ivars().file.conflict.borrow_mut();
        let Some(State::Git(resolving)) = state.as_mut() else {
            return;
        };
        resolving.model.follow(&view.document())
    };
    if changed {
        refresh(view);
    }
}

/// Gives the open place at the caret `choice`, as one undo step, and goes on to the next open place.
pub(crate) fn choose(view: &EditorTextView, choice: Choice) {
    let caret = view.selectedRange().location;
    let made = {
        let mut state = view.ivars().file.conflict.borrow_mut();
        let Some(State::Git(resolving)) = state.as_mut() else {
            return;
        };
        resolving.model.follow(&view.document());
        let Some(place) = resolving.model.place_near(caret) else {
            return;
        };
        resolving
            .model
            .choose(&mut view.document_mut(), place, choice)
            .map(|change| (change, place))
    };
    match made {
        Ok((change, place)) => {
            view.apply_model_changes(std::slice::from_ref(&change));
            update_dirty(view);
            refresh(view);
            go_to_open(view, place);
        }
        Err(error) => ide_core::diag::report("choosing a side of a git conflict", format!("{error:?}")),
    }
}

/// Puts the caret on the first open place from `from` on, else the first one, and shows it.
fn go_to_open(view: &EditorTextView, from: usize) {
    let start = {
        let state = view.ivars().file.conflict.borrow();
        let Some(State::Git(resolving)) = state.as_ref() else {
            return;
        };
        let model = &resolving.model;
        let at = model.open().find(|&at| at >= from).or_else(|| model.open().next());
        at.and_then(|at| model.places().get(at))
            .map(|place| place.utf16.clone())
    };
    let Some(range) = start else { return };
    view.setSelectedRange(NSRange::new(range.start, 0));
    view.scrollRangeToVisible(NSRange::new(range.start, range.len()));
    refresh(view);
}

/// Shows the lines the place at the caret started from against ours and against theirs.
pub(crate) fn show_base(view: &EditorTextView) {
    let (Some(workspace), Some(path)) = (view.workspace(), view.document().path().map(Path::to_path_buf)) else {
        return;
    };
    let caret = view.selectedRange().location;
    let place = {
        let state = view.ivars().file.conflict.borrow();
        let Some(State::Git(resolving)) = state.as_ref() else {
            return;
        };
        let model = &resolving.model;
        model
            .place_near(caret)
            .and_then(|at| model.places().get(at))
            .filter(|place| place.state == PlaceState::Open)
            .and_then(|place| Some((place.base.clone()?, place.ours.clone(), place.theirs.clone())))
    };
    if let Some((base, ours, theirs)) = place {
        crate::compare::show_base(view.cx(), &workspace, &path, &base, &ours, &theirs);
    }
}

/// Saves the file, checks that no conflict markers are left in it and has the Git panel stage it; with markers left
/// the bar says so and the caret goes to the first.
pub(crate) fn mark_resolved(view: &EditorTextView) {
    if !matches!(*view.ivars().file.conflict.borrow(), Some(State::Git(_))) {
        return;
    }
    crate::saving::save_then(
        view,
        false,
        Box::new(|view, outcome| {
            if matches!(outcome, Outcome::Written) {
                saved(view);
            }
        }),
    );
}

fn saved(view: &EditorTextView) {
    let (left, written) = {
        let document = view.document();
        let left = has_markers(document.text());
        (
            left,
            written_with_markers(document.snapshot().base(), document.is_dirty()),
        )
    };
    {
        let mut state = view.ivars().file.conflict.borrow_mut();
        let Some(State::Git(resolving)) = state.as_mut() else {
            return;
        };
        resolving.markers_left = left;
    }
    if left {
        refresh(view);
        super::go_to_conflict(view, true);
        return;
    }
    if written {
        // The save raced an edit that took out the last markers; the file has to hold that edit before git stages it.
        return mark_resolved(view);
    }
    let checked = view.document().written_bytes();
    if let (Some(workspace), Some(path)) = (view.workspace(), view.document().path()) {
        crate::host::events_host().stage_resolved(workspace.id(), path, checked);
    }
    set(view, None);
}

fn has_markers(text: &ide_document::Text) -> bool {
    !merge::conflict_markers(&text.to_string()).is_empty()
}

/// Whether the file as the last save wrote it, `base`, may still hold conflict markers; without it, whether the text
/// differs from the file.
fn written_with_markers(base: Option<&ide_document::Text>, dirty: bool) -> bool {
    base.map_or(dirty, has_markers)
}

/// Asks, then deletes the file of a deletion conflict: it goes to the Trash, the Git panel stages its deletion and the
/// editor closes.
pub(crate) fn delete_file(view: &EditorTextView) {
    let (Some(workspace), Some(path)) = (view.workspace(), view.document().path().map(Path::to_path_buf)) else {
        return;
    };
    if delete_question(view, &path).run_modal() != NSAlertFirstButtonReturn {
        return;
    }
    let url = NSURL::fileURLWithPath(&ns(&path.to_string_lossy()));
    if let Err(error) = NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None) {
        let detail = error.localizedDescription().to_string();
        ide_ui_common::alert::warn(view.mtm(), t("Die Datei ließ sich nicht löschen."), &detail);
        return;
    }
    crate::host::events_host().stage_resolved(workspace.id(), &path, None);
    set(view, None);
    crate::closing::give_up(view.cx(), view);
    if let Some(tab) = view.ivars().tab.get() {
        workspace.close_tab(tab);
    }
}

/// The question before the file of a deletion conflict goes; Return cancels.
fn delete_question(view: &EditorTextView, path: &Path) -> Alert {
    let name = crate::display_name(path);
    Alert::new(view.mtm(), &tf("„{}“ löschen?", &[&name]))
        .warning()
        .informative(t(
            "Die Datei kommt in den Papierkorb, und ihre Löschung wird vorgemerkt. Ungesicherte Änderungen gehen verloren.",
        ))
        .button(t("Datei löschen"), Role::Destructive)
        .button(t("Abbrechen"), Role::CancelOnReturn)
}

#[cfg(test)]
mod tests {
    use ide_document::Text;

    use super::*;

    #[test]
    fn a_file_written_with_markers_is_not_staged() {
        let marked = Text::new("<<<<<<< ours\na\n=======\nb\n>>>>>>> theirs\n");
        assert!(written_with_markers(Some(&marked), false));
        assert!(!written_with_markers(Some(&Text::new("a\n")), true));
        assert!(written_with_markers(None, true));
        assert!(!written_with_markers(None, false));
    }
}

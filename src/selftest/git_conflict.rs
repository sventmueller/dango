//! The `git-conflict` scenario (E345): a merge stops at two conflicting places of one file. The diff tab offers
//! "Konflikte lösen", which opens the file with the bar; the bar follows the caret, takes theirs at one place and both
//! at the other, each as one undo step, and an undo opens its place again. "Als gelöst markieren" saves the file and
//! the Git panel stages it. Pictures of the bar in light and dark appearance.

use std::path::{Path, PathBuf};

use ide_git::{CommitOptions, Policy};
use ide_ui_git::probe as panel;
use objc2::rc::Retained;
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::git::{append, fixture_git, open_repository, pictures, wait_for, window_of, write};
use super::{check, finish, give_up, give_up_saying, helpers};
use crate::editor::EditorTextView;
use crate::selftest::helpers::editor_in;
use crate::util::main_soon;

const SCENARIO: &str = "git-conflict";
const PROJECT: &str = "git-conflict-project";
const FILE: &str = "conflict.txt";

/// Git joins conflicting places with fewer than four unchanged lines between them into one.
const BASE: &str = "alpha\none\nmiddle 1\nmiddle 2\nmiddle 3\nmiddle 4\nmiddle 5\ntwo\nomega\n";
const OURS: &str = "alpha\none ours\nmiddle 1\nmiddle 2\nmiddle 3\nmiddle 4\nmiddle 5\ntwo ours\nomega\n";
const THEIRS: &str = "alpha\none theirs\nmiddle 1\nmiddle 2\nmiddle 3\nmiddle 4\nmiddle 5\ntwo theirs\nomega\n";
/// Theirs at the first place, ours then theirs at the second.
const RESOLVED: &str =
    "alpha\none theirs\nmiddle 1\nmiddle 2\nmiddle 3\nmiddle 4\nmiddle 5\ntwo ours\ntwo theirs\nomega\n";

pub(crate) fn run() {
    let folder = helpers::folder(PROJECT);
    std::thread::spawn(move || {
        let made = make_repository(&folder);
        main_soon(move || match made {
            Ok(()) => open(&folder),
            Err(error) => give_up_saying(SCENARIO, "a repository with a merge conflict is made", error),
        });
    });
}

/// A repository whose merge of `topic` stopped at two places of `FILE` both branches changed.
fn make_repository(folder: &Path) -> Result<(), String> {
    let git = fixture_git()?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let repo = git.init(folder, Policy::Trusted).map_err(|e| e.to_string())?;
    append(
        &repo.git_dir().join("config"),
        "[user]\n\tname = Selftest\n\temail = selftest@example.invalid\n",
    )?;
    let commit = |text: &str, message: &str| -> Result<(), String> {
        write(folder, FILE, text)?;
        repo.stage_all().map_err(|e| e.to_string())?;
        repo.commit(message, CommitOptions::default())
            .map(drop)
            .map_err(|e| e.to_string())
    };
    commit(BASE, "Base")?;
    let main = repo
        .current_branch()
        .map_err(|e| e.to_string())?
        .ok_or("no branch after the first commit")?;
    repo.switch_to_new_branch("topic", None).map_err(|e| e.to_string())?;
    commit(THEIRS, "Theirs")?;
    repo.switch_branch(&main).map_err(|e| e.to_string())?;
    commit(OURS, "Ours")?;
    match repo.merge_branch("topic", "Merge topic") {
        Err(ide_git::Error::Conflicts { .. }) => Ok(()),
        other => Err(format!("the merge did not stop at conflicts: {other:?}")),
    }
}

fn open(folder: &Path) {
    let Some((root, _)) = open_repository(folder, SCENARIO) else {
        return;
    };
    wait_for(
        root,
        |c| panel::seen(c).is_some_and(|s| !s.busy && s.conflicts.iter().any(|p| p == Path::new(FILE))),
        listed,
    );
}

fn listed(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root).filter(|_| ok) else {
        return give_up(SCENARIO, "the Git panel lists the file under Konflikte");
    };
    panel::show_conflict_diff(&controller, Path::new(FILE));
    wait_for(root, |c| panel::offers_resolve(c, Path::new(FILE)), offered);
}

fn offered(root: PathBuf, ok: bool) {
    check("the diff tab of a file with conflicts offers „Konflikte lösen“", ok, "");
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    panel::press_resolve(&controller, Path::new(FILE));
    let file = opened_path(&root);
    wait_for(
        root,
        move |c| editor(c, &file).is_some_and(|view| open_places(&view) == Some(2)),
        bar_shown,
    );
}

fn editor(controller: &crate::window::WindowController, file: &Path) -> Option<Retained<EditorTextView>> {
    editor_in(controller, file)
}

/// The file as the Git panel opens it: under the repository's resolved root, which for a temporary folder is
/// `/private/var/…` while the window's root is `/var/…`.
fn opened_path(root: &Path) -> PathBuf {
    let file = root.join(FILE);
    file.canonicalize().unwrap_or(file)
}

fn view_of(root: &Path) -> Option<Retained<EditorTextView>> {
    window_of(root).and_then(|c| editor(&c, &opened_path(root)))
}

fn places(view: &EditorTextView) -> Vec<(bool, usize)> {
    ide_ui_editor::probe::git_conflict_places(view).unwrap_or_default()
}

fn open_places(view: &EditorTextView) -> Option<usize> {
    ide_ui_editor::probe::git_conflict_places(view).map(|places| places.iter().filter(|(open, _)| *open).count())
}

fn bar_shown(root: PathBuf, ok: bool) {
    let Some(view) = view_of(&root).filter(|_| ok) else {
        return give_up(
            SCENARIO,
            "„Konflikte lösen“ opens the file with the bar and its two places",
        );
    };
    let bar = ide_ui_editor::probe::conflict_bar(&view);
    let name = crate::editor::display_name(&root.join(FILE));
    let expected = [
        t("Basis zeigen"),
        t("Unsere"),
        t("Ihre"),
        t("Beide"),
        t("Als gelöst markieren"),
    ];
    check(
        "the bar counts the open places and offers every choice, marking resolved last",
        bar.as_ref().is_some_and(|(message, buttons)| {
            *message == tf("„{}“: {} offene Git-Konflikte", &[name.as_str(), "2"])
                && buttons.iter().map(String::as_str).eq(expected)
        }),
        format!("{bar:?}"),
    );
    pictures(root, "git-conflict-bar", choose_theirs);
}

/// Puts the caret into the place `index` and presses `title`; whether the bar had the button.
fn choose(view: &EditorTextView, index: usize, title: &str) -> bool {
    let Some(&(_, start)) = places(view).get(index) else {
        return false;
    };
    view.setSelectedRange(NSRange::new(start + 1, 0));
    ide_ui_editor::probe::press_conflict_button(view, title)
}

/// Runs `then` once AppKit closed the undo group of the last choice, which it does once an event passed.
fn after_undo_group(root: PathBuf, then: fn(PathBuf)) {
    helpers::post_event();
    let probe = root.clone();
    helpers::wait_until(
        move || view_of(&probe).is_none_or(|v| v.undoManager().is_none_or(|undo| undo.groupingLevel() == 0)),
        move |_| helpers::next_turn(move || then(root)),
    );
}

fn choose_theirs(root: PathBuf) {
    let Some(view) = view_of(&root) else {
        return give_up(SCENARIO, "the file stays open");
    };
    let pressed = choose(&view, 0, t("Ihre"));
    check(
        "„Ihre“ takes their lines at the first place and decides it",
        pressed && places(&view).first().is_some_and(|(open, _)| !open) && open_places(&view) == Some(1),
        helpers::text_of(&view),
    );
    after_undo_group(root, choose_both);
}

fn choose_both(root: PathBuf) {
    let Some(view) = view_of(&root) else {
        return give_up(SCENARIO, "the file stays open");
    };
    let pressed = choose(&view, 1, t("Beide"));
    check(
        "„Beide“ takes our lines, then theirs, at the second place",
        pressed && helpers::text_of(&view) == RESOLVED && open_places(&view) == Some(0),
        helpers::text_of(&view),
    );
    after_undo_group(root, undo_both);
}

fn undo_both(root: PathBuf) {
    let Some(undo) = view_of(&root).and_then(|view| view.undoManager()) else {
        return give_up(SCENARIO, "the editor has an undo manager");
    };
    undo.undo();
    let probe = root.clone();
    helpers::wait_until(
        move || view_of(&probe).is_some_and(|view| open_places(&view) == Some(1)),
        move |reopened| {
            let text = view_of(&root).map(|view| helpers::text_of(&view)).unwrap_or_default();
            check(
                "an undo brings the second place's markers back and opens it again",
                reopened && text.contains("<<<<<<<") && text.contains("one theirs\n"),
                text,
            );
            choose_both_again(root);
        },
    );
}

fn choose_both_again(root: PathBuf) {
    let Some(view) = view_of(&root) else {
        return give_up(SCENARIO, "the file stays open");
    };
    let pressed = choose(&view, 1, t("Beide")) && helpers::text_of(&view) == RESOLVED;
    if !pressed || !ide_ui_editor::probe::press_conflict_button(&view, t("Als gelöst markieren")) {
        return give_up_saying(
            SCENARIO,
            "the place can be decided again and marked resolved",
            helpers::text_of(&view),
        );
    }
    wait_for(
        root,
        |c| {
            panel::seen(c)
                .is_some_and(|s| !s.busy && s.conflicts.is_empty() && s.staged.iter().any(|p| p == Path::new(FILE)))
        },
        staged,
    );
}

fn staged(root: PathBuf, ok: bool) {
    let on_disk = std::fs::read_to_string(root.join(FILE)).unwrap_or_default();
    let bar = view_of(&root).and_then(|view| ide_ui_editor::probe::conflict_bar(&view));
    check(
        "„Als gelöst markieren“ saves the file, hides the bar and the Git panel stages it",
        ok && on_disk == RESOLVED && bar.is_none(),
        format!("{on_disk:?}, bar {bar:?}"),
    );
    finish(SCENARIO);
}

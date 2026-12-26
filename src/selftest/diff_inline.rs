//! The `diff-inline` scenario (E344): in a repository whose file has one changed word and a block of three lines moved
//! further down, the diff tab marks the changed words of the changed line on a stronger ground and shows the moved
//! lines with a sign of their own whose tooltip names the line they moved to or from. The switch in the diff's header
//! puts the old and the new state side by side (E568), and the file's history follows it across a rename (E567).

use std::path::{Path, PathBuf};
use std::process::Command;

use splat_i18n::tf;

use super::git::{open_repository, wait_for, window_of};
use super::helpers::when_drawn;
use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::window::WindowController;
use ide_ui_git::probe::{self as panel, DiffLine};

const SCENARIO: &str = "diff-inline";
const PROJECT: &str = "diff-inline-project";
const FILE: &str = "src/lib.rs";
/// The file's name in the first commit.
const OLD_FILE: &str = "src/first.rs";
const FIRST: &str = "First state";
const RENAME: &str = "Rename the file and greet the world";
/// A window this wide has room for a diff in two columns beside the Git panel.
const WIDE: f64 = 1500.0;
const MOVED: [&str; 3] = ["const ONE: u32 = 1;", "const TWO: u32 = 2;", "const THREE: u32 = 3;"];
const MOVED_MARKER: &str = "⇅";

/// Ten functions that keep the block's old and new place in hunks of their own.
fn filler() -> String {
    (1..=10).map(|n| format!("fn f{n}() {{}}\n")).collect()
}

/// The committed file: the block right below the greeting.
fn before() -> String {
    format!(
        "fn greet() -> &'static str {{\n    \"hello world\"\n}}\n\n{}\n{}",
        MOVED.map(|line| format!("{line}\n")).concat(),
        filler()
    )
}

/// The changed file: another word in the greeting, and the block at the end.
fn after() -> String {
    format!(
        "fn greet() -> &'static str {{\n    \"hello there\"\n}}\n\n{}\n{}",
        filler(),
        MOVED.map(|line| format!("{line}\n")).concat()
    )
}

/// The line, from 1, that `line` starts in `text`.
fn line_of(text: &str, line: &str) -> usize {
    text.lines().position(|l| l == line).map_or(0, |at| at + 1)
}

/// Runs git in `dir` without the user's configuration.
fn git(dir: &Path, args: &[&str]) -> Result<(), String> {
    let output = Command::new("/usr/bin/git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Selftest")
        .env("GIT_AUTHOR_EMAIL", "selftest@example.invalid")
        .env("GIT_COMMITTER_NAME", "Selftest")
        .env("GIT_COMMITTER_EMAIL", "selftest@example.invalid")
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

fn make(dir: &Path) -> Result<(), String> {
    let write = |content: String| std::fs::write(dir.join(FILE), content).map_err(|e| e.to_string());
    git(dir, &["init", "--quiet", "--initial-branch=main"])?;
    git(dir, &["add", OLD_FILE])?;
    git(dir, &["commit", "--quiet", "-m", FIRST])?;
    git(dir, &["mv", OLD_FILE, FILE])?;
    write(before())?;
    git(dir, &["commit", "--quiet", "--all", "-m", RENAME])?;
    write(after())
}

pub(crate) fn run() {
    let first = before().replace("hello world", "hello");
    let dir = match super::helpers::make_project(PROJECT, &[(OLD_FILE, &first)]) {
        Ok(dir) => dir,
        Err(error) => return give_up_saying(SCENARIO, "the repository's folder is made", error.to_string()),
    };
    if let Err(error) = make(&dir) {
        return give_up_saying(SCENARIO, "a repository with a changed file is made", error);
    }
    let Some((root, _)) = open_repository(&dir, SCENARIO) else {
        return;
    };
    wait_for(
        root,
        |c| panel::seen(c).is_some_and(|seen| seen.changes.iter().any(|path| path.ends_with(FILE))),
        |root, listed| {
            check("the Git panel lists the changed file", listed, "");
            let Some(controller) = window_of(&root) else {
                return give_up(SCENARIO, "the repository's window is open");
            };
            panel::show_diff(&controller, Path::new(FILE), false);
            wait_for(root, |c| !lines(c).is_empty(), marks);
        },
    );
}

fn lines(controller: &WindowController) -> Vec<DiffLine> {
    panel::diff_lines(controller, Path::new(FILE), false).unwrap_or_default()
}

fn marks(root: PathBuf, read: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the repository's window is open");
    };
    let lines = lines(&controller);
    check(
        "the diff tab shows the file's lines",
        read,
        format!("{} lines", lines.len()),
    );
    let find = |marker: &str, text: &str| lines.iter().find(|l| l.marker == marker && l.text.contains(text));
    let removed = find("−", "hello world");
    let added = find("+", "hello there");
    check(
        "the changed line marks only the changed word, on both sides",
        removed.is_some_and(|l| l.marked.len() == 1 && l.marked[0].contains("world") && !l.marked[0].contains("hello"))
            && added.is_some_and(|l| {
                l.marked.len() == 1 && l.marked[0].contains("there") && !l.marked[0].contains("hello")
            }),
        format!("{removed:?} / {added:?}"),
    );
    let (old, new) = (before(), after());
    let moved: Vec<&DiffLine> = lines.iter().filter(|l| l.marker == MOVED_MARKER).collect();
    let says = |line: &str, from: bool| {
        let (text, phrase) = if from {
            (&old, "Verschoben von Zeile {}")
        } else {
            (&new, "Verschoben nach Zeile {}")
        };
        tf(phrase, &[&line_of(text, line).to_string()])
    };
    let both_ends = MOVED.iter().all(|line| {
        let tips: Vec<Option<&str>> = moved
            .iter()
            .filter(|l| l.text == *line)
            .map(|l| l.tooltip.as_deref())
            .collect();
        tips.len() == 2
            && tips.contains(&Some(says(line, false).as_str()))
            && tips.contains(&Some(says(line, true).as_str()))
    });
    check(
        "the moved block shows as moved at its old and new place, each naming the other's line",
        both_ends && moved.len() == 2 * MOVED.len() && moved.iter().all(|l| l.marked.is_empty()),
        format!("{moved:?}"),
    );
    check(
        "unchanged and moved lines mark no words",
        lines
            .iter()
            .filter(|l| l.marker != "−" && l.marker != "+")
            .all(|l| l.marked.is_empty()),
        "",
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "diff-inline");
        let mut frame = window.frame();
        frame.size.width = WIDE;
        window.setFrame_display(frame, true);
    }
    check(
        "the diff's header has the switch between one and two columns",
        panel::click_diff_columns(&controller, Path::new(FILE), false, true),
        "",
    );
    wait_for(
        root,
        |c| !sides(c).is_empty(),
        |root, ok| when_drawn(root, move |root| two_columns(root, ok)),
    );
}

fn sides(controller: &WindowController) -> Vec<[Option<DiffLine>; 2]> {
    panel::diff_sides(controller, Path::new(FILE), false)
}

fn two_columns(root: PathBuf, shown: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the repository's window is open");
    };
    let rows = sides(&controller);
    let changed = rows.iter().find_map(|row| match row {
        [Some(old), Some(new)] if old.marker == "−" && new.marker == "+" => Some((old, new)),
        _ => None,
    });
    check(
        "the old line stands left of the new one, each with its changed word marked",
        shown
            && changed.is_some_and(|(old, new)| {
                old.text.contains("hello world")
                    && new.text.contains("hello there")
                    && [(old, "world"), (new, "there")]
                        .iter()
                        .all(|(line, word)| line.marked.len() == 1 && line.marked[0].contains(word))
            }),
        format!("{changed:?}"),
    );
    let is_moved = |line: &DiffLine| line.marker == MOVED_MARKER;
    let alone = |row: &[Option<DiffLine>; 2]| row.iter().flatten().count() == 1;
    let moved: Vec<_> = rows.iter().filter(|row| row.iter().flatten().any(is_moved)).collect();
    check(
        "a moved line stands alone on its side, and an unchanged one on both",
        moved.len() == 2 * MOVED.len()
            && moved.iter().all(|row| alone(row))
            && rows
                .iter()
                .filter(|row| row.iter().flatten().any(|line| line.marker == " "))
                .all(|[old, new]| old.as_ref().map(|line| &line.text) == new.as_ref().map(|line| &line.text)),
        format!("{rows:?}"),
    );
    check(
        "no text of the two columns is cut off",
        panel::diff_sides_fit(&controller, Path::new(FILE), false),
        "",
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "diff-two-columns");
    }
    panel::click_diff_columns(&controller, Path::new(FILE), false, false);
    wait_for(root, |c| sides(c).is_empty() && !lines(c).is_empty(), one_column);
}

fn one_column(root: PathBuf, back: bool) {
    check("the switch leads back to one column", back, "");
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the repository's window is open");
    };
    panel::show_file_history(&controller, Path::new(FILE));
    wait_for(
        root,
        |c| shows_version(c, 0, |lines| lines.iter().any(|l| l.marker == "+")),
        |root, ok| when_drawn(root, move |root| history(root, ok)),
    );
}

/// Whether the file's history has the commit in `row` chosen and its diff fits `shown`.
fn shows_version(controller: &WindowController, row: usize, shown: impl Fn(&[DiffLine]) -> bool) -> bool {
    panel::file_history(controller, Path::new(FILE)).is_some_and(|seen| seen.chosen == Some(row) && shown(&seen.lines))
}

fn history(root: PathBuf, shown: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the repository's window is open");
    };
    let seen = panel::file_history(&controller, Path::new(FILE));
    check(
        "the history of the file lists its commits across the rename, with the diff of the newest",
        shown
            && seen.as_ref().is_some_and(|seen| {
                let changed = |marker: &str| seen.lines.iter().filter(|l| l.marker == marker).count();
                seen.rows == [RENAME, FIRST] && changed("+") == 1 && changed("−") == 1
            }),
        format!("{seen:?}"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "file-history");
    }
    panel::choose_version(&controller, Path::new(FILE), 1);
    wait_for(
        root,
        |c| shows_version(c, 1, |lines| !lines.is_empty() && lines.iter().all(|l| l.marker == "+")),
        |_, ok| {
            check(
                "the first commit shows the whole file as added under its old name",
                ok,
                "",
            );
            finish(SCENARIO);
        },
    );
}

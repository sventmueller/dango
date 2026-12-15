//! The `diff-inline` scenario (E344): in a repository whose file has one changed word and a block of three lines moved
//! further down, the diff tab marks the changed words of the changed line on a stronger ground and shows the moved
//! lines with a sign of their own whose tooltip names the line they moved to or from.

use std::path::{Path, PathBuf};
use std::process::Command;

use splat_i18n::tf;

use super::git::{open_repository, wait_for, window_of};
use super::{check, finish, give_up, give_up_saying, snapshot};
use ide_ui_git::selftest::{self as panel, DiffLine};

const SCENARIO: &str = "diff-inline";
const PROJECT: &str = "diff-inline-project";
const FILE: &str = "src/lib.rs";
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
    git(dir, &["init", "--quiet", "--initial-branch=main"])?;
    git(dir, &["add", FILE])?;
    git(dir, &["commit", "--quiet", "-m", "First state"])?;
    std::fs::write(dir.join(FILE), after()).map_err(|e| e.to_string())
}

pub(crate) fn run() {
    let dir = match super::helpers::make_project(PROJECT, &[(FILE, &before())]) {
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

fn lines(controller: &crate::window::WindowController) -> Vec<DiffLine> {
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
    }
    finish(SCENARIO);
}

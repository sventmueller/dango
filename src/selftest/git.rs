//! The `git` scenario: in a new repository with a committed and a changed file, the Git panel lists the changes,
//! stages a file and a single hunk, discards a change, commits, pushes and fetches through the code its controls
//! run, shows diffs and counts the files on the badge; `flows` goes on with branches, diverged and conflicting
//! pulls and cancelling, `askpass` with git's password sheet and the web links, `sheets` with a refusing hook and a
//! staged secret. Pictures are taken in light and dark appearance.

mod askpass;
mod flows;
mod history;
pub(super) mod message;
mod sheets;
pub(super) mod stash;

use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_git::{CommitOptions, Git};
use ide_process::Supervisor;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSAppearance, NSApplication, NSButton, NSModalResponse, NSTextField, NSTextView, NSView};

use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::util::{main_soon, ns};
use crate::window::{self, Panel, WindowController};
use ide_ui_git::selftest as panel;

const SCENARIO: &str = "git";
const WAIT: Duration = Duration::from_secs(25);
/// How long a sheet may take to show and slide in.
const SHEET_IN: Duration = Duration::from_secs(5);

const README: &str = "README.md";
const LIBRARY: &str = "src/lib.rs";
const NOTES: &str = "notes.txt";

pub(crate) fn run() {
    let folder = crate::selftest::helpers::folder("git-project");
    std::thread::spawn(move || {
        let made = make_repository(&folder);
        main_soon(move || match made {
            Ok(()) => open(folder),
            Err(error) => {
                give_up_saying(SCENARIO, "a test repository is made", error);
            }
        });
    });
}

/// git for the test repositories, without the user's or the system's configuration.
pub(super) fn fixture_git() -> Result<Git, String> {
    let mut environment = crate::environment::wait(Duration::from_secs(15))
        .ok_or("the login shell's environment did not arrive")?
        .to_vec();
    environment.push(("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()));
    environment.push(("GIT_CONFIG_NOSYSTEM".into(), "1".into()));
    Ok(Git::new(Supervisor::global(), environment))
}

/// A repository with a history that branches and merges, then a changed line in the README, two changed regions in the
/// library and an untracked file, and a remote beside it that takes pushes to its checked-out branch.
fn make_repository(folder: &Path) -> Result<(), String> {
    let git = fixture_git()?;
    std::fs::create_dir_all(folder.join("src")).map_err(|e| e.to_string())?;
    let repo = git.init(folder, ide_git::Policy::Trusted).map_err(|e| e.to_string())?;
    let remote = folder.with_file_name("git-remote");
    std::fs::create_dir_all(&remote).map_err(|e| e.to_string())?;
    let upstream = git.init(&remote, ide_git::Policy::Trusted).map_err(|e| e.to_string())?;
    let user = "[user]\n\tname = Selftest\n\temail = selftest@example.invalid\n";
    append(
        &upstream.git_dir().join("config"),
        &format!("{user}[receive]\n\tdenyCurrentBranch = ignore\n"),
    )?;
    append(
        &repo.git_dir().join("config"),
        &format!(
            "{user}[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
            upstream.root().display()
        ),
    )?;
    let numbered = |changed: &[usize]| -> String {
        (1..=30)
            .map(|n| {
                if changed.contains(&n) {
                    format!("    let line_{n} = {n} * 2; // changed\n")
                } else {
                    format!("    let line_{n} = {n};\n")
                }
            })
            .collect()
    };
    write(folder, README, "# Selftest\n\nA repository for the Git panel.\n")?;
    write(folder, LIBRARY, &numbered(&[]))?;
    repo.stage_all().map_err(|e| e.to_string())?;
    repo.commit("First state", CommitOptions::default())
        .map_err(|e| e.to_string())?;
    let main = repo
        .current_branch()
        .map_err(|e| e.to_string())?
        .ok_or("no branch after the first commit")?;
    repo.switch_to_new_branch("topic", None).map_err(|e| e.to_string())?;
    write(folder, "topic.txt", "topic\n")?;
    repo.stage_all().map_err(|e| e.to_string())?;
    repo.commit("Topic work", CommitOptions::default())
        .map_err(|e| e.to_string())?;
    repo.switch_branch(&main).map_err(|e| e.to_string())?;
    write(folder, "second.txt", "second\n")?;
    repo.stage_all().map_err(|e| e.to_string())?;
    repo.commit("Second state", CommitOptions::default())
        .map_err(|e| e.to_string())?;
    repo.merge_branch("topic", "Merge topic").map_err(|e| e.to_string())?;
    write(
        folder,
        README,
        "# Selftest\n\nA repository for the Git panel, changed.\n",
    )?;
    write(folder, LIBRARY, &numbered(&[3, 27]))?;
    write(folder, NOTES, "untracked\n")
}

pub(super) fn write(folder: &Path, path: &str, content: &str) -> Result<(), String> {
    std::fs::write(folder.join(path), content).map_err(|e| e.to_string())
}

pub(super) fn append(file: &Path, text: &str) -> Result<(), String> {
    let mut content = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    content.push_str(text);
    std::fs::write(file, content).map_err(|e| e.to_string())
}

/// Runs `job` on the repository at `root` on a thread of its own, then `then` on the main thread.
pub(super) fn in_background(root: PathBuf, job: fn(&Path) -> Result<(), String>, then: impl FnOnce(PathBuf) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let then = dispatch2::MainThreadBound::new(then, mtm);
    std::thread::spawn(move || {
        let done = job(&root);
        main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let then = then.into_inner(mtm);
            match done {
                Ok(()) => then(root),
                Err(error) => {
                    give_up_saying(SCENARIO, "a step of the test repository works", error);
                }
            }
        });
    });
}

fn open(folder: PathBuf) {
    if let Some((root, _)) = open_repository(&folder, SCENARIO) {
        wait_for(root, lists_changes, listed);
    }
}

/// Opens the repository at `folder` trusted, with the Git panel showing; its root and window, or none after a failed
/// check that ends `scenario`.
pub(super) fn open_repository(folder: &Path, scenario: &'static str) -> Option<(PathBuf, Retained<WindowController>)> {
    let root = super::helpers::open_trusted(folder);
    let Some(controller) = window_of(&root) else {
        give_up_saying(
            scenario,
            "the repository opens in a window",
            format!("{:?}", window::open_projects(&crate::context::app())),
        );
        return None;
    };
    controller.sidebar().activate_panel(Panel::Git);
    Some((root, controller))
}

pub(super) use super::helpers::project_window as window_of;

/// `helpers::wait_on` with the longer limit of the scenarios around a repository.
pub(super) fn wait_for(
    root: PathBuf,
    ready: impl Fn(&WindowController) -> bool + 'static,
    then: impl FnOnce(PathBuf, bool) + 'static,
) {
    super::helpers::wait_on_within(root, WAIT, ready, then);
}

/// Takes the picture `name` of the window of `root` in light, then in dark appearance, then goes on with `then`.
pub(super) fn pictures(root: PathBuf, name: &'static str, then: fn(PathBuf)) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if let Some(window) = window_of(&root).and_then(|c| c.window()) {
        snapshot(&window, name);
    }
    let app = NSApplication::sharedApplication(mtm);
    let dark = NSAppearance::appearanceNamed(crate::util::constant!(objc2_app_kit::NSAppearanceNameDarkAqua));
    app.setAppearance(dark.as_deref());
    drawn(&root.clone(), move || {
        if let Some(window) = window_of(&root).and_then(|c| c.window()) {
            snapshot(&window, &format!("{name}-dark"));
        }
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).setAppearance(None);
        }
        drawn(&root.clone(), move || then(root));
    });
}

/// Runs `then` once the window of `root` drew itself as it stands, or at once when it is gone.
fn drawn(root: &Path, then: impl FnOnce() + 'static) {
    match window_of(root).and_then(|c| c.window()) {
        Some(window) => super::helpers::wait_drawn(&window, then),
        None => then(),
    }
}

/// `pictures` once the sheet on the window of `root` has slid in, its frame unmoved between two looks; macOS 27 draws
/// a sheet into its window, and a capture of the sheet's own window comes out blank.
pub(super) fn sheet_pictures(root: PathBuf, name: &'static str, then: fn(PathBuf)) {
    let probe = root.clone();
    let last = std::cell::Cell::new(None);
    let still = move || {
        let frame = window_of(&probe)
            .and_then(|c| c.window())
            .and_then(|w| w.attachedSheet())
            .filter(|sheet| sheet.isVisible())
            .map(|sheet| {
                let f = sheet.frame();
                [f.origin.x, f.origin.y, f.size.width, f.size.height]
            });
        frame.is_some() && last.replace(frame) == frame
    };
    super::helpers::wait_within(SHEET_IN, still, move |_| {
        drawn(&root.clone(), move || pictures(root, name, then));
    });
}

/// Ends the sheet on the window of `root` as a click on the button that gives `response` would, after typing `text`
/// into its field; whether there was a sheet.
pub(super) fn answer_sheet(root: &Path, response: NSModalResponse, text: Option<&str>) -> bool {
    let Some(window) = window_of(root).and_then(|c| c.window()) else {
        return false;
    };
    let Some(sheet) = window.attachedSheet() else {
        return false;
    };
    if let (Some(text), Some(content)) = (text, sheet.contentView())
        && let Some(field) = editable_field(&content)
    {
        field.setStringValue(&ns(text));
    }
    window.endSheet_returnCode(&sheet, response);
    true
}

/// The views of the sheet on the window of `root`, depth first.
pub(super) fn sheet_views(root: &Path) -> Vec<Retained<NSView>> {
    fn collect(view: &NSView, into: &mut Vec<Retained<NSView>>) {
        for subview in view.subviews().iter() {
            collect(&subview, into);
            into.push(subview);
        }
    }
    let mut views = vec![];
    let content = window_of(root)
        .and_then(|c| c.window())
        .and_then(|w| w.attachedSheet())
        .and_then(|sheet| sheet.contentView());
    if let Some(content) = content {
        collect(&content, &mut views);
    }
    views
}

/// The text in the text views of the sheet on the window of `root`, such as git's output or the findings.
fn sheet_text(root: &Path) -> String {
    sheet_views(root)
        .iter()
        .filter_map(|view| view.downcast_ref::<NSTextView>().map(|text| text.string().to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the sheet on the window of `controller` has laid out its buttons, which AppKit does after it begins.
pub(super) fn sheet_ready(controller: &WindowController) -> bool {
    controller
        .folder()
        .project()
        .is_some_and(|root| sheet_default_button(&root).is_some())
}

/// The title of the button Return presses in the sheet on the window of `root`.
pub(super) fn sheet_default_button(root: &Path) -> Option<String> {
    // An alert begun while the app is not active keeps its default here and clears the button's key equivalent.
    let sheet = window_of(root).and_then(|c| c.window()).and_then(|w| w.attachedSheet());
    if let Some(cell) = sheet.and_then(|sheet| sheet.defaultButtonCell()) {
        return Some(cell.title().to_string());
    }
    sheet_views(root).iter().find_map(|view| {
        let button = view.downcast_ref::<NSButton>()?;
        (button.keyEquivalent().to_string() == "\r").then(|| button.title().to_string())
    })
}

fn editable_field(view: &NSView) -> Option<Retained<NSTextField>> {
    for subview in view.subviews().iter() {
        if let Some(field) = subview.downcast_ref::<NSTextField>()
            && field.isEditable()
        {
            return Some(field.retain());
        }
        if let Some(found) = editable_field(&subview) {
            return Some(found);
        }
    }
    None
}

fn names(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn has(paths: &[PathBuf], name: &str) -> bool {
    paths.iter().any(|p| p == Path::new(name))
}

fn lists_changes(controller: &WindowController) -> bool {
    panel::seen(controller).is_some_and(|seen| [README, LIBRARY, NOTES].iter().all(|name| has(&seen.changes, name)))
}

/// The remote buttons share the line of the panel's title, at its right end, with the branch below that line.
fn title_row(controller: &WindowController) {
    let row = crate::window::panel_title_row(controller);
    let Some((title, row)) = row else {
        return check("the Git panel's remote buttons sit in its title row", false, "no panel");
    };
    check(
        "the Git panel's remote buttons sit in its title row",
        title == Panel::Git.title()
            && (row.title_middle - row.buttons_middle).abs() < 3.0
            && row.width - row.buttons_end < 10.0
            && row.buttons_start - row.text_end > 20.0,
        format!(
            "{title:?} at {:.1}, buttons at {:.1} from {:.1} to {:.1} of {:.1}",
            row.title_middle, row.buttons_middle, row.buttons_start, row.buttons_end, row.width
        ),
    );
}

fn listed(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let seen = panel::seen(&controller);
    check(
        "the Git panel lists the changed files",
        ok,
        seen.as_ref().map_or_else(
            || "no panel".into(),
            |s| {
                format!(
                    "{}: {} ({} commits, {} rows)",
                    s.phase,
                    names(&s.changes),
                    s.commits,
                    s.rows
                )
            },
        ),
    );
    let tip = crate::window::symbol_tip(&controller, Panel::Git);
    check(
        "the Git symbol carries no badge, its tooltip counts the changed files",
        tip == (Some(splat_i18n::tf("{}, {} Änderungen", &[Panel::Git.title(), "3"])), 0),
        format!("{tip:?}"),
    );
    let count = crate::window::git_symbol_count(&controller);
    check(
        "the Git symbol shows the number of changed files beside it",
        count.as_deref() == Some("3"),
        format!("{count:?}"),
    );
    title_row(&controller);
    panel::select_file(&controller, Path::new(README));
    if let Some(window) = controller.window() {
        snapshot(&window, "git-changes");
    }
    if !ok {
        return give_up(SCENARIO, "the Git panel lists the changed files");
    }
    let tabs = crate::window::tab_count(&controller);
    panel::preview_diff(&controller, Path::new(README), false);
    panel::preview_diff(&controller, Path::new(LIBRARY), false);
    let previews = crate::window::tab_previews(&controller);
    let shown: Vec<String> = previews
        .iter()
        .map(|(title, preview, _)| if *preview { format!("[{title}]") } else { title.clone() })
        .collect();
    check(
        "a single click on a change opens its diff in a tab of its own",
        crate::window::tab_count(&controller) == tabs + 2
            && previews.iter().all(|(_, preview, _)| !*preview)
            && previews.iter().any(|(title, _, _)| title.starts_with("lib.rs")),
        shown.join(", "),
    );
    panel::stage(&controller, Path::new(README));
    wait_for(root, readme_staged, staged);
}

fn readme_staged(controller: &WindowController) -> bool {
    panel::seen(controller).is_some_and(|seen| has(&seen.staged, README) && !has(&seen.changes, README))
}

fn staged(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let seen = panel::seen(&controller);
    check(
        "staging moves a file to Vorgemerkt",
        ok,
        seen.as_ref().map_or_else(String::new, |s| {
            format!("staged: {}; changes: {}", names(&s.staged), names(&s.changes))
        }),
    );
    let tip = crate::window::symbol_tip(&controller, Panel::Git);
    check(
        "a staged file still counts once in the Git symbol's tooltip",
        tip == (Some(splat_i18n::tf("{}, {} Änderungen", &[Panel::Git.title(), "3"])), 0),
        format!("{tip:?}"),
    );
    pictures(root, "git-panel", |root| {
        if let Some(controller) = window_of(&root) {
            panel::show_diff(&controller, Path::new(README), true);
        }
        wait_for(root, readme_diff_read, readme_diff);
    });
}

fn readme_diff_read(controller: &WindowController) -> bool {
    panel::diff_counts(controller, Path::new(README), true).is_some_and(|(rows, _)| rows > 0)
}

fn readme_diff(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let counts = panel::diff_counts(&controller, Path::new(README), true);
    check(
        "the diff tab shows the staged change",
        ok && counts.is_some_and(|(_, hunks)| hunks == 1),
        format!("{counts:?} (rows, hunks)"),
    );
    panel::copy_diff(&controller, Path::new(README), true);
    // SAFETY: The string type is AppKit's constant.
    let copied = unsafe {
        objc2_app_kit::NSPasteboard::generalPasteboard().stringForType(objc2_app_kit::NSPasteboardTypeString)
    }
    .map(|s| s.to_string())
    .unwrap_or_default();
    check(
        "copying the diff's rows gives the hunk's title and its lines with their markers",
        copied.starts_with("@@ -")
            && copied.contains("\n−A repository for the Git panel.\n")
            && copied.contains("\n+A repository for the Git panel, changed.\n"),
        &copied,
    );
    pictures(root, "git-diff", |root| {
        if let Some(controller) = window_of(&root) {
            panel::show_diff(&controller, Path::new(LIBRARY), false);
        }
        wait_for(root, library_diff_read, library_diff);
    });
}

fn library_diff_read(controller: &WindowController) -> bool {
    panel::diff_counts(controller, Path::new(LIBRARY), false).is_some_and(|(_, hunks)| hunks == 2)
}

fn library_diff(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let counts = panel::diff_counts(&controller, Path::new(LIBRARY), false);
    check(
        "a file with two changed regions shows two hunks",
        ok,
        format!("{counts:?} (rows, hunks)"),
    );
    if !ok {
        return give_up(SCENARIO, "a file with two changed regions shows two hunks");
    }
    panel::stage_hunk(&controller, Path::new(LIBRARY), 0);
    wait_for(root, one_hunk_staged, hunk_staged);
}

fn one_hunk_staged(controller: &WindowController) -> bool {
    let in_both = panel::seen(controller).is_some_and(|seen| has(&seen.staged, LIBRARY) && has(&seen.changes, LIBRARY));
    in_both && panel::diff_counts(controller, Path::new(LIBRARY), false).is_some_and(|(_, hunks)| hunks == 1)
}

fn hunk_staged(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let counts = panel::diff_counts(&controller, Path::new(LIBRARY), false);
    check(
        "staging one hunk leaves the other unstaged",
        ok,
        format!("unstaged diff {counts:?} (rows, hunks)"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "git-hunk");
    }
    panel::discard(&controller, Path::new(LIBRARY));
    let asked = crate::window::has_sheet(&controller);
    check("discarding asks first", asked, "");
    if !asked {
        return give_up(SCENARIO, "discarding asks first");
    }
    if !answer_sheet(&root, objc2_app_kit::NSAlertFirstButtonReturn, None) {
        return give_up(SCENARIO, "the sheet is there to answer");
    }
    wait_for(root, library_discarded, discarded);
}

fn library_discarded(controller: &WindowController) -> bool {
    panel::seen(controller).is_some_and(|seen| has(&seen.staged, LIBRARY) && !has(&seen.changes, LIBRARY))
}

fn discarded(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let text = std::fs::read_to_string(root.join(LIBRARY)).unwrap_or_default();
    check(
        "discarding drops the unstaged change of a tracked file and keeps the staged one",
        ok && text.contains("let line_27 = 27;\n") && text.contains("let line_3 = 3 * 2;"),
        names(&panel::seen(&controller).map(|s| s.changes).unwrap_or_default()),
    );
    panel::commit(&controller, "");
    let problem = panel::seen(&controller).and_then(|s| s.problem);
    check(
        "a commit without a message is refused inline",
        problem.as_deref() == Some(splat_i18n::t("Die Commit-Nachricht fehlt.")),
        format!("{problem:?}"),
    );
    pictures(root, "git-problem", |root| {
        if let Some(controller) = window_of(&root) {
            panel::commit(&controller, "Change from the selftest");
        }
        wait_for(root, committed_twice, committed);
    });
}

fn committed_twice(controller: &WindowController) -> bool {
    panel::seen(controller).is_some_and(|seen| seen.commits == 5 && seen.staged.is_empty() && !seen.busy)
}

fn committed(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let seen = panel::seen(&controller);
    check(
        "a commit after the secrets check lands in the history",
        ok,
        seen.as_ref().map_or_else(String::new, |s| {
            format!(
                "{} commits; staged: {}; problem: {:?}",
                s.commits,
                names(&s.staged),
                s.problem
            )
        }),
    );
    let rows = seen.map_or(0, |s| s.rows);
    panel::refresh_ages(&controller);
    let after = panel::seen(&controller).map_or(0, |s| s.rows);
    check(
        "saying the commits' ages again keeps the list",
        rows == after,
        format!("{rows} then {after}"),
    );
    if !ok {
        return give_up(SCENARIO, "a commit after the secrets check lands in the history");
    }
    panel::open_commit(&controller, TOPIC_WORK);
    wait_for(root, |c| !panel::commit_rows(c, TOPIC_WORK).is_empty(), commit_opened);
}

/// The commit of the side branch the fixture merges.
const TOPIC_WORK: &str = "Topic work";

fn commit_opened(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let rows = panel::commit_rows(&controller, TOPIC_WORK);
    check(
        "a click on a commit in the graph lists the files it changed below it",
        ok && rows == [PathBuf::from("topic.txt")],
        names(&rows),
    );
    panel::show_commit_diff(&controller, TOPIC_WORK, Path::new("topic.txt"));
    wait_for(
        root,
        |c| panel::commit_diff_counts(c, TOPIC_WORK, Path::new("topic.txt")).is_some_and(|(rows, _)| rows > 0),
        commit_diff,
    );
}

fn commit_diff(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let counts = panel::commit_diff_counts(&controller, TOPIC_WORK, Path::new("topic.txt"));
    check(
        "a file below a commit shows what the commit changed in it",
        ok && counts == Some((2, 1)),
        format!("{counts:?}"),
    );
    panel::select_commit(&controller, TOPIC_WORK);
    pictures(root, "git-graph", |root| {
        if let Some(controller) = window_of(&root) {
            panel::click(&controller, panel::Control::Push);
        }
        wait_for(root, idle_with_upstream, pushed);
    });
}

fn idle_with_upstream(controller: &WindowController) -> bool {
    panel::seen(controller).is_some_and(|seen| !seen.busy && (seen.upstream.is_some() || seen.problem.is_some()))
}

fn pushed(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let seen = panel::seen(&controller);
    check(
        "a first push goes to origin and sets the upstream",
        ok && seen
            .as_ref()
            .is_some_and(|s| s.upstream.is_some() && s.problem.is_none()),
        seen.as_ref()
            .map_or_else(String::new, |s| format!("{:?}, problem {:?}", s.upstream, s.problem)),
    );
    panel::click(&controller, panel::Control::Fetch);
    wait_for(root, |c| panel::seen(c).is_some_and(|s| !s.busy), fetched);
}

fn fetched(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    let problem = panel::seen(&controller).and_then(|s| s.problem);
    check(
        "fetch runs and ends without a problem",
        ok && problem.is_none(),
        format!("{problem:?}"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "git-pushed");
    }
    flows::start(root);
}

/// Opens a folder without git that the user does not trust yet.
pub(super) fn open_plain_folder() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let plain = crate::selftest::helpers::folder("plain-folder");
    let _ = std::fs::create_dir_all(&plain);
    crate::app::open_project(&crate::context::app(), mtm, plain.clone());
    let plain = plain.canonicalize().unwrap_or(plain);
    wait_for(plain, |c| phase_is(c, "Untrusted"), untrusted);
}

fn phase_is(controller: &WindowController, phase: &str) -> bool {
    panel::seen(controller).is_some_and(|seen| seen.phase == phase)
}

fn untrusted(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    controller.sidebar().activate_panel(Panel::Git);
    check("an untrusted folder runs no git and says why", ok, "");
    let shown = ide_ui_git::toolbar_seen(&controller);
    check(
        "an untrusted folder shows no branch in the toolbar",
        !shown.is_empty() && shown.iter().all(Option::is_none),
        format!("{shown:?}"),
    );
    let tip = crate::window::symbol_tip(&controller, Panel::Git);
    check(
        "an untrusted folder counts no changes on the Git symbol",
        tip == (Some(Panel::Git.title().to_string()), 0),
        format!("{tip:?}"),
    );
    let count = crate::window::git_symbol_count(&controller);
    check(
        "an untrusted folder shows no number beside the Git symbol",
        count.is_none(),
        format!("{count:?}"),
    );
    if let Some(window) = controller.window() {
        snapshot(&window, "git-untrusted");
    }
    crate::project::trust(&root);
    ide_ui_git::trust_changed_in(&root);
    wait_for(root, |c| phase_is(c, "NotRepository"), not_a_repository);
}

fn not_a_repository(root: PathBuf, ok: bool) {
    let Some(controller) = window_of(&root) else {
        return give_up(SCENARIO, "the folder's window is open");
    };
    check("a trusted folder without git offers to make a repository", ok, "");
    if let Some(window) = controller.window() {
        snapshot(&window, "git-no-repository");
    }
    panel::press(&controller, objc2::sel!(ideGitInit:));
    wait_for(root, |c| phase_is(c, "Ready"), initialized);
}

fn initialized(root: PathBuf, ok: bool) {
    check(
        "making a repository there turns the folder into one the panel reads",
        ok && root.join(".git").is_dir(),
        "",
    );
    finish(SCENARIO);
}

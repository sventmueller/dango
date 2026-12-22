//! The `workspaces-welcome` scenario: a workspace whose last tab closed shows its project's start page, with the
//! folder's name and place, a status line with the branch and the changed files, the steps that start work and the
//! file the user looked at to continue, which opens again from there; light and dark, and as `workspaces-welcome-rtl`
//! in Arabic, right to left.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua};
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::helpers::{self, wait_until, wait_within, window_of};
use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::util::{constant, main_soon};
use crate::window::WindowController;

const PROJECT: &str = "welcome-project";
const FILE: &str = "main.rs";
/// How long the Git panel may take to read the repository, under the load of parallel runs.
const READ: Duration = Duration::from_secs(60);

/// The scenario the run is: `workspaces-welcome` in the Mac's language, `workspaces-welcome-rtl` in Arabic.
fn scenario() -> &'static str {
    if std::env::var("IDE_SELFTEST").is_ok_and(|s| s == "workspaces-welcome-rtl") {
        "workspaces-welcome-rtl"
    } else {
        "workspaces-welcome"
    }
}

pub(super) fn run() {
    let root = match helpers::make_project(PROJECT, &[(FILE, "fn main() {}\n")]) {
        Ok(root) => root,
        Err(error) => return give_up_saying(scenario(), "the scenario's folder is made", error.to_string()),
    };
    std::thread::spawn(move || {
        let made = repository(&root);
        main_soon(move || match made {
            Ok(()) => opened(helpers::open_trusted(&root)),
            Err(error) => give_up_saying(scenario(), "the folder is a repository with one changed file", error),
        });
    });
}

/// Commits the folder's file on `main` and changes it after, so the status line has one changed file to name.
fn repository(root: &Path) -> Result<(), String> {
    git(root, &["init", "--quiet", "--initial-branch=main"])?;
    git(root, &["add", FILE])?;
    git(root, &["commit", "--quiet", "-m", "Start"])?;
    std::fs::write(root.join(FILE), "fn main() {\n    println!(\"hello\");\n}\n").map_err(|e| e.to_string())
}

/// Runs git in `dir` without the user's configuration.
pub(super) fn git(dir: &Path, args: &[&str]) -> Result<(), String> {
    let output = Command::new("/usr/bin/git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Ada")
        .env("GIT_AUTHOR_EMAIL", "ada@example.invalid")
        .env("GIT_COMMITTER_NAME", "Ada")
        .env("GIT_COMMITTER_EMAIL", "ada@example.invalid")
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(())
}

/// Looks at the file in an editor, so the window remembers it, then closes every tab.
fn opened(root: PathBuf) {
    let file = root.join(FILE);
    let probe = root.clone();
    helpers::wait_for_editor(&probe, &file, move |editor| {
        let (Some(editor), Some(controller)) = (editor, window_of(&root)) else {
            return give_up(scenario(), "the file opens in an editor of the workspace");
        };
        if let Some(window) = editor.window() {
            window.makeFirstResponder(Some(&editor));
        }
        editor.setSelectedRange(NSRange::new(0, 0));
        for id in controller.tab_ids() {
            controller.close_tab(id);
        }
        let probe = root.clone();
        wait_until(
            move || window_of(&probe).is_some_and(|c| crate::probe::tab_titles(&c) == [t("Willkommen")]),
            move |closed| {
                if !closed {
                    return give_up(scenario(), "closing every tab leaves the welcome tab");
                }
                let probe = root.clone();
                wait_within(
                    READ,
                    move || {
                        window_of(&probe)
                            .and_then(|c| crate::probe::welcome_seen(&c))
                            .is_some_and(|s| !s.status.is_empty())
                    },
                    move |_| page(root),
                );
            },
        );
    });
}

/// The start page names the project and its state, offers the steps that start work and the file to continue.
fn page(root: PathBuf) {
    let Some(controller) = window_of(&root) else {
        return give_up(scenario(), "the workspace stays open");
    };
    let Some(seen) = crate::probe::welcome_seen(&controller) else {
        return give_up(scenario(), "the workspace shows its welcome tab");
    };
    check(
        "the start page names the project large and its folder below",
        seen.title == PROJECT && seen.path == crate::app::display_path(&root),
        format!("{:?}, {:?}", seen.title, seen.path),
    );
    let branch = tf("Branch {}", &["main"]);
    // Files the app may write into a trusted folder count as changes too, so any number of changed files passes.
    let several = t("{} geänderte Dateien");
    let counted = seen.status.contains(t("1 geänderte Datei"))
        || several.split("{}").all(|part| seen.status.contains(part.trim()));
    check(
        "the status line names the branch and the changed files",
        seen.status.contains(&branch) && counted,
        &seen.status,
    );
    let mut starts = seen.starts.clone();
    starts.sort();
    let mut expected = [
        t("Neuer AI-Thread"),
        t("Neues Terminal"),
        t("Schnell öffnen …"),
        t("Neuer Auftrag …"),
    ];
    expected.sort_unstable();
    check(
        "the page offers a new agent tab, a terminal, Open Quickly and a new work order",
        starts == expected,
        format!("{:?}", seen.starts),
    );
    check(
        "the file the user looked at is there to continue",
        seen.continued.contains(&format!("file:{FILE}")),
        format!("{:?}", seen.continued),
    );
    pictures(&controller);
    let pressed = crate::probe::press_welcome(&controller, FILE);
    wait_until(
        move || window_of(&root).is_some_and(|c| crate::probe::tab_titles(&c).iter().any(|title| title == FILE)),
        move |opened| {
            check("a click on the file opens it again", pressed && opened, "");
            finish(scenario());
        },
    );
}

fn pictures(controller: &WindowController) {
    let Some(window) = controller.window() else { return };
    window.displayIfNeeded();
    snapshot(&window, &format!("{}-page", scenario()));
    window.setAppearance(NSAppearance::appearanceNamed(constant!(NSAppearanceNameDarkAqua)).as_deref());
    snapshot(&window, &format!("{}-page-dark", scenario()));
    window.setAppearance(None);
}

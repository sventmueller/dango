//! The `snappy-workspaces` scenario: four workspaces of one window, each with editor tabs and a terminal, are switched
//! through one by one as the user's input comes, measured with the stall detector as `snappy-tabs` is.

use std::path::PathBuf;

use ide_ui_common::workspace_host::WindowId;

use super::helpers::{self, wait_until, window_of};
use super::snappy::{appkit_budget, measure, measured_within, record};
use super::snappy_input::{spread, steps};
use super::{check, finish, give_up};
use crate::window::workspaces;

const SCENARIO: &str = "snappy-workspaces";
const FOLDERS: usize = 4;
/// The editor tabs of each workspace, beside its terminal.
const FILES: usize = 5;
/// The switches measured, several rounds through every workspace.
const SWITCHES: usize = FOLDERS * 6;

fn folder(n: usize) -> PathBuf {
    let files: Vec<(String, String)> = (0..FILES)
        .map(|f| {
            (
                format!("file{f}.rs"),
                format!("// workspace {n}, file {f}\nfn main() {{}}\n"),
            )
        })
        .collect();
    let named: Vec<(&str, &str)> = files.iter().map(|(n, c)| (n.as_str(), c.as_str())).collect();
    let name = format!("{SCENARIO}-{n}");
    let root = helpers::make_project(&name, &named).unwrap_or_else(|_| helpers::root(&name));
    crate::project::trust(&root);
    root.canonicalize().unwrap_or(root)
}

pub(super) fn run() {
    let folders: Vec<PathBuf> = (0..FOLDERS).map(folder).collect();
    open_next(folders, 0);
}

/// Opens folder `at` as the next workspace with its tabs, then the one after it.
fn open_next(folders: Vec<PathBuf>, at: usize) {
    let Some(root) = folders.get(at).cloned() else {
        return helpers::wait_windows_drawn(move || warm_up(folders));
    };
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, root.clone());
    }
    let probe = root.clone();
    wait_until(
        move || window_of(&probe).is_some_and(|c| !c.workspace().is_away()),
        move |opened| {
            let Some(controller) = window_of(&root).filter(|_| opened) else {
                return give_up(SCENARIO, "each folder opens as a workspace that shows");
            };
            for f in 0..FILES {
                controller.tabs().open_file(&root.join(format!("file{f}.rs")));
            }
            crate::terminal::open_tab(&controller, Some(&root));
            let probe = root.clone();
            wait_until(
                move || window_of(&probe).is_some_and(|c| crate::probe::tab_count(&c) > FILES),
                move |ready| {
                    if !ready {
                        return give_up(SCENARIO, "each workspace has its editor tabs and a terminal");
                    }
                    open_next(folders, at + 1);
                },
            );
        },
    );
}

/// The id of a window of the group, through which every switch steps.
fn group(folders: &[PathBuf]) -> Option<WindowId> {
    folders.first().and_then(|root| window_of(root)).map(|c| c.id())
}

fn switch(id: WindowId) {
    let shown = crate::host::window(id).and_then(|c| {
        let members = workspaces::members(&c);
        members.into_iter().find(|member| !member.workspace().is_away())
    });
    if let Some(shown) = shown {
        workspaces::step(&shown, 1);
    }
}

/// Each workspace shows once first, which lays out and draws its windows for the first time as opening it does.
fn warm_up(folders: Vec<PathBuf>) {
    let Some(id) = group(&folders) else {
        return give_up(SCENARIO, "the workspaces share a window");
    };
    let members = crate::host::window(id).map_or(0, |c| workspaces::members(&c).len());
    check(
        "four folders are workspaces of one window",
        members == FOLDERS,
        format!("{members}"),
    );
    steps(
        FOLDERS,
        move |_| switch(id),
        move |_| helpers::wait_windows_drawn(move || measure_switches(id)),
    );
}

fn measure_switches(id: WindowId) {
    measure();
    steps(
        SWITCHES,
        move |_| switch(id),
        move |times| {
            record("snappy-workspaces: a switch", &times);
            measured_within(
                "switching through four workspaces with their tabs and terminals never holds up input",
                &spread(&times),
                appkit_budget(),
            );
            let shown = crate::host::window(id)
                .map(|c| {
                    workspaces::members(&c)
                        .iter()
                        .filter(|m| !m.workspace().is_away())
                        .count()
                })
                .unwrap_or_default();
            check("one workspace shows after the switches", shown == 1, format!("{shown}"));
            finish(SCENARIO);
        },
    );
}

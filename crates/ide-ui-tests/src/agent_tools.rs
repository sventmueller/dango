//! The panel's tests as agents' tools (docs/phase-40.md): an agent sees the tests, runs them and debugs one, in the panel
//! the user watches. It stops only the run it started, and what the user has to allow it says instead of asking.

use std::path::PathBuf;
use std::time::Duration;

use ide_core::lane::READS;
use ide_test::{Scope, Tool};
use ide_ui_common::disk::asked_here;
use ide_ui_common::util::main_after;
use ide_ui_common::waiting::End;
use ide_ui_common::workbench::Panels;
use ide_ui_common::workspace_host::Workspace;
use ide_ui_debug::agent_tools::{Asked, Done, Refusal, start_test};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker};

use crate::flow::{Access, Around, Event};
use crate::host::{State, of};
use crate::panel::TestsPanel;

mod choosing;
mod report;

pub use choosing::Which;

/// How long the panel may look for its tests before what is known counts.
const LISTING: Duration = Duration::from_secs(60);

fn panel(state: &State, window: Workspace) -> Result<Retained<TestsPanel>, Refusal> {
    window.parts_ready();
    let panel = of(state, window).ok_or_else(|| Refusal::new("The project has no Tests panel."))?;
    match panel.access() {
        Access::Allowed => Ok(panel),
        Access::Untrusted => Err(Refusal::new(
            "Tests only run in folders the user trusts; ask them to trust this one.",
        )),
        Access::WaitsForServer => Err(Refusal::new(
            "The user has not allowed this project to run programs on its server yet; ask them to run the tests once from the Tests panel, which asks for it.",
        )),
    }
}

/// Has `then` called once the panel knows its tests, or with what it knows once it took too long. A tool such as Go
/// does not say which file its tests are in, so those in the file `named` are found in its text.
fn listed(panel: &TestsPanel, named: Option<PathBuf>, then: impl FnOnce(&TestsPanel) + 'static) {
    panel.tell(Event::Needed);
    wait(
        panel,
        LISTING,
        |panel| !panel.flow().is_listing(),
        move |panel, _| match named {
            Some(file) => placed(panel, file, then),
            None => then(panel),
        },
    );
}

fn placed(panel: &TestsPanel, file: PathBuf, then: impl FnOnce(&TestsPanel) + 'static) {
    let (handle, read) = (panel.handle(), file.clone());
    asked_here(
        MainThreadMarker::from(panel),
        &READS,
        "finding the tests in a file",
        move || {
            let text = std::fs::read_to_string(&read)
                .inspect_err(|why| ide_core::diag::report("finding the tests in a file", why))
                .unwrap_or_default();
            ide_test::board::in_source(&read, &text)
        },
        move |found| {
            handle.with(|panel| {
                panel.board_mut().place(&file, &found);
                then(panel);
            });
        },
    );
}

fn wait(
    panel: &TestsPanel,
    within: Duration,
    ready: impl Fn(&TestsPanel) -> bool + 'static,
    done: impl FnOnce(&TestsPanel, End) + 'static,
) {
    let waiting = &panel.ivars().agents.waiting;
    let id = waiting.wait(ready, done);
    let handle = panel.handle();
    main_after(within, move || {
        handle.with(|panel| panel.ivars().agents.waiting.end(panel, id, End::Late));
    });
    waiting.look(panel);
}

/// The tests the panel knows that `which` names, with how each stands.
pub fn list(state: &State, window: Workspace, which: Which, asked: Asked, done: Done) {
    let panel = match panel(state, window) {
        Ok(panel) => panel,
        Err(why) => return done(Err(why)),
    };
    listed(&panel, which.path.clone(), move |panel| {
        let flow = panel.flow();
        let text = report::listed(&flow.board, flow.tools(), &which, flow.is_testing(), &*asked.shown);
        drop(flow);
        done(Ok(text));
    });
}

/// Runs the tests `which` names and says how they ended.
pub fn run(state: &State, window: Workspace, which: Which, asked: Asked, done: Done) {
    let panel = match panel(state, window) {
        Ok(panel) => panel,
        Err(why) => return done(Err(why)),
    };
    listed(&panel, which.path.clone(), move |panel| {
        if (asked.taken_back)() {
            return done(Err(Refusal::new("Cancelled.")));
        }
        if panel.flow().is_testing() {
            return done(Err(Refusal::new("Tests run already; `tests` shows how they stand.")));
        }
        let chosen = {
            let flow = panel.flow();
            let folders = flow.tools().to_vec();
            choosing::choose(&flow.board, &folders, &which)
        };
        match chosen {
            Ok(chosen) => begin(panel, chosen, asked, done),
            Err(why) => done(Err(why)),
        }
    });
}

fn begin(panel: &TestsPanel, chosen: Vec<(Tool, Scope)>, asked: Asked, done: Done) {
    if chosen.is_empty() {
        return done(Err(Refusal::new(
            "The panel found no tool that runs tests in this project.",
        )));
    }
    let agents = &panel.ivars().agents;
    agents.began(&asked.agent);
    for (tool, scope) in chosen.clone() {
        panel.tell(Event::Run(tool, scope));
    }
    // The user can start or stop runs meanwhile, so whose they are ends with the last one.
    agents.waiting.wait(
        |panel| !panel.flow().is_testing(),
        |panel, _| panel.ivars().agents.ended(),
    );
    wait(
        panel,
        asked.within,
        |panel| !panel.flow().is_testing(),
        move |panel, end| {
            let flow = panel.flow();
            let text = report::ran(&flow, &chosen, end == End::Late, &*asked.shown);
            drop(flow);
            done(Ok(text));
        },
    );
}

/// Stops the tests `agent` runs.
pub fn stop(state: &State, window: Workspace, agent: &str) -> Result<String, Refusal> {
    let panel = panel(state, window)?;
    if !panel.flow().is_testing() {
        return Ok("No tests run.".to_owned());
    }
    if !panel.ivars().agents.is_of(agent) {
        return Err(Refusal::new(
            "The tests that run are not yours; only who started them stops them.",
        ));
    }
    panel.tell(Event::Stop);
    Ok("Stopped.".to_owned())
}

/// Debugs the one test called `name`, in `path` where that is given.
pub fn debug(state: &State, window: Workspace, (name, path): (String, Option<PathBuf>), asked: Asked, done: Done) {
    let panel = match panel(state, window) {
        Ok(panel) => panel,
        Err(why) => return done(Err(why)),
    };
    listed(&panel, path.clone(), move |panel| {
        let which = Which {
            test: Some(name),
            path,
            failed: false,
        };
        let found = {
            let flow = panel.flow();
            choosing::one(&flow.board, flow.tools(), &which)
        };
        let (tool, id) = match found {
            Ok(found) => found,
            Err(why) => return done(Err(why)),
        };
        let Some((title, program)) = panel.program(tool, &id) else {
            let why = format!("Tests of {} cannot be debugged.", tool.name());
            return done(Err(Refusal::quoting(why)));
        };
        match panel.debugger() {
            Some(debugger) => start_test(&debugger, window, (title, program), asked, done),
            None => done(Err(Refusal::new("The project has no debugger."))),
        }
    });
}

//! Tests and the debugger as agents' tools: finds the files a call names, off the main thread, and hands it to the
//! panels the user watches.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ide_dap::persisted::Breakpoint;
use ide_document::syntax::Language;
use ide_mcp::link::Reason;
use ide_mcp::reading::foreign;
use ide_ui_common::workspace_host::Workspace;
use ide_ui_debug::agent_tools::{self as debugger, Asked, Done, Program, Refusal, Step, View};
use ide_ui_tests::agent_tools::{self as tests, Which};

use super::code;
use super::errands::{Call, Job, named, path};
use crate::util::main_soon;
use crate::window::AppContext;

/// The longest an agent may have a call wait, below what the server gives it.
const LONGEST: u64 = 600;
/// How many lines of a console `debug_state` shows.
const CONSOLE: usize = 40;

/// Why nothing of the project runs for an agent in a working tree of its own.
const ELSEWHERE: &str = "You work in another working tree than the one the user has open here, whose tests and programs \
                         are not those of your changes. Use your own tools.";

pub(super) fn run(cx: &Rc<AppContext>, call: Call, job: &Job) {
    let file = ["path", "program"]
        .iter()
        .map(|name| call.text(name))
        .find(|text| !text.is_empty())
        .map(|text| path(job, text));
    let starts = matches!(call.tool.name, "run_tests" | "debug_start" | "debug_breakpoint");
    let (cwd, project) = (job.cwd.clone(), job.project.clone());
    let (back, job) = (cx.back(), job.clone());
    let go = crate::server_agents::on_main(move |found: Result<Option<PathBuf>, Reason>| {
        if call.cancel.is_cancelled() {
            return call.fail("Cancelled.");
        }
        match found {
            Ok(file) => {
                back.with(|cx| start(cx, call, &job, file));
            }
            Err(why) => call.fail(why),
        }
    });
    crate::server_agents::off_main(move || {
        if starts && is_elsewhere(&cwd, &project) {
            return go(Err(Reason::from(ELSEWHERE)));
        }
        go(file.map(|file| code::shown(&cwd, &project, &file)).transpose());
    });
}

/// Whether `cwd` lies in another working tree of the repository of `project`.
fn is_elsewhere(cwd: &Path, project: &Path) -> bool {
    ide_core::main_guard::blocking("finding the working tree of an agent");
    let found = |folder: &Path| {
        ide_git_files::find(&folder.canonicalize().ok()?)
            .inspect_err(|error| ide_core::diag::report("finding the working tree of an agent", error))
            .ok()?
    };
    let common = |found: &ide_git_files::Found| found.common.canonicalize().ok();
    (found(cwd).zip(found(project))).is_some_and(|(own, open)| own.root != open.root && common(&own) == common(&open))
}

fn start(cx: &Rc<AppContext>, call: Call, job: &Job, file: Option<PathBuf>) {
    let Some(workspace) = Workspace::open(job.who.workspace) else {
        return call.fail("The window of the project was closed meanwhile.");
    };
    match call.tool.name {
        "tests" | "run_tests" | "stop_tests" => test(cx, call, job, (workspace, file)),
        "debug_start" => debug(cx, call, job, (workspace, file)),
        "debug_breakpoint" => breakpoint(cx, call, job, (workspace, file)),
        _ => drive(cx, call, job, workspace),
    }
}

/// The text `name` of `call`, if it says anything.
fn text(call: &Call, name: &str) -> Option<String> {
    Some(call.text(name).to_owned()).filter(|text| !text.trim().is_empty())
}

fn asked(call: &Call, job: &Job, seconds: u64) -> Asked {
    let within = call.number("seconds").unwrap_or(seconds).clamp(1, LONGEST);
    let (cancel, job) = (call.cancel.clone(), job.clone());
    Asked {
        agent: job.who.agent.clone(),
        within: Duration::from_secs(within),
        shown: Arc::new(move |path| named(&job, path)),
        taken_back: Arc::new(move || cancel.is_cancelled()),
    }
}

/// Answers `call` with what `source` says.
fn answer(call: Call, source: &'static str) -> Done {
    Box::new(move |told| match told {
        Ok(text) => call.done(foreign(source, &text)),
        Err(Refusal { why, quotes: true }) => call.fail(foreign(source, &why)),
        Err(Refusal { why, .. }) => call.fail(why),
    })
}

/// Has `undo` run on the main thread if the agent takes `call` back.
fn on_cancel(cx: &AppContext, call: &Call, undo: impl FnOnce(&AppContext) + Send + 'static) {
    let back = cx.back();
    call.cancel.on_cancel(move || {
        main_soon(move || {
            back.with(|cx| undo(cx));
        });
    });
}

fn test(cx: &AppContext, call: Call, job: &Job, (workspace, path): (Workspace, Option<PathBuf>)) {
    let which = Which {
        test: text(&call, "test"),
        path,
        failed: call.arguments["failed"].as_bool().unwrap_or_default(),
    };
    let asked = asked(&call, job, 300);
    match call.tool.name {
        "tests" => tests::list(cx.tests(), workspace, which, asked, answer(call, "the tests")),
        "run_tests" => {
            let agent = asked.agent.clone();
            on_cancel(cx, &call, move |cx| {
                // Refused where the run is not this agent's, which then goes on.
                drop(tests::stop(cx.tests(), workspace, &agent));
            });
            tests::run(cx.tests(), workspace, which, asked, answer(call, "the tests"));
        }
        _ => answer(call, "the tests")(tests::stop(cx.tests(), workspace, &asked.agent)),
    }
}

fn debug(cx: &AppContext, call: Call, job: &Job, (workspace, file): (Workspace, Option<PathBuf>)) {
    let (configuration, test, program) = (
        text(&call, "configuration"),
        text(&call, "test"),
        text(&call, "program"),
    );
    if [&configuration, &test, &program].into_iter().flatten().count() != 1 {
        return call.fail("Name exactly one of `configuration`, `test` and `program`.");
    }
    let asked = asked(&call, job, 120);
    let agent = asked.agent.clone();
    on_cancel(cx, &call, move |cx| {
        debugger::give_up(cx.debug(), workspace, &agent);
    });
    if let Some(name) = test {
        return tests::debug(cx.tests(), workspace, (name, file), asked, answer(call, "the debugger"));
    }
    let program = match (configuration, file) {
        (Some(name), _) => Program::Configuration(name),
        (None, Some(file)) => {
            let language = Language::detect(Some(&file), "").map_or_else(String::new, |found| found.name().to_owned());
            Program::File(file, language)
        }
        (None, None) => return call.fail("`program` names no file."),
    };
    debugger::start(cx.debug(), workspace, program, asked, answer(call, "the debugger"));
}

fn breakpoint(cx: &AppContext, call: Call, job: &Job, (workspace, file): (Workspace, Option<PathBuf>)) {
    let line = (call.number("line").filter(|line| *line > 0)).and_then(|line| usize::try_from(line - 1).ok());
    let (Some(file), Some(line)) = (file, line) else {
        return call.fail("`path` and `line` have to name a line of a file, from 1.");
    };
    let asked = asked(&call, job, 1);
    let told = if call.text("action") == "remove" {
        debugger::clear_breakpoint(cx.debug(), workspace, (&file, line), &asked)
    } else {
        let set = Breakpoint {
            condition: text(&call, "condition"),
            hit_condition: text(&call, "hits"),
            log_message: text(&call, "log"),
            ..Breakpoint::new(file, line)
        };
        debugger::set_breakpoint(cx.debug(), workspace, set, &asked)
    };
    answer(call, "the debugger")(told);
}

fn view(call: &Call) -> View {
    let number = |name: &str| call.number(name).and_then(|number| usize::try_from(number).ok());
    View {
        session: call.number("session"),
        thread: call.number("thread").and_then(|thread| i64::try_from(thread).ok()),
        frame: number("frame").unwrap_or_default(),
        depth: number("depth").unwrap_or(1).min(3),
        lines: CONSOLE,
    }
}

fn drive(cx: &AppContext, call: Call, job: &Job, workspace: Workspace) {
    let (state, view, asked) = (cx.debug(), view(&call), asked(&call, job, 30));
    match call.tool.name {
        "debug_state" => debugger::state(state, workspace, view, asked, answer(call, "the debugger")),
        "debug_step" => {
            let step = match call.text("action") {
                "continue" => Step::Continue,
                "over" => Step::Over,
                "into" => Step::Into,
                "out" => Step::Out,
                "pause" => Step::Pause,
                _ => return call.fail("`action` is one of continue, over, into, out and pause."),
            };
            debugger::step(state, workspace, step, view, asked, answer(call, "the debugger"));
        }
        "debug_evaluate" => match text(&call, "expression") {
            Some(expression) => {
                debugger::evaluate(state, workspace, expression, view, asked, answer(call, "the debugger"));
            }
            None => call.fail("`expression` is empty."),
        },
        "debug_stop" => debugger::stop(state, workspace, view.session, asked, answer(call, "the debugger")),
        _ => call.fail("The app does not know this tool."),
    }
}

#[cfg(test)]
mod folders {
    use super::*;

    #[test]
    fn another_working_tree_of_the_project_is_elsewhere_and_its_own_folders_are_not() {
        let dir = ide_core::testing::scratch("agent-trees");
        let project = dir.join("p");
        let git = project.join(".git");
        std::fs::create_dir_all(git.join("worktrees/w")).unwrap();
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(git.join("worktrees/w/commondir"), "../..\n").unwrap();
        let tree = project.join(".trees/w");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(
            tree.join(".git"),
            format!("gitdir: {}\n", git.join("worktrees/w").display()),
        )
        .unwrap();
        assert!(is_elsewhere(&tree, &project));
        assert!(!is_elsewhere(&project.join("src"), &project));
        assert!(!is_elsewhere(&tree, &tree));
    }
}

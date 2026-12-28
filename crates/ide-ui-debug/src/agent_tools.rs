//! The debugger as agents' tools (docs/phase-40.md): an agent starts sessions, steps and looks at values in the panel the
//! user watches. It drives only the sessions it started and reads the others, takes away only breakpoints agents set,
//! and says what the user has to allow instead of asking them.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explain;
use ide_dap::persisted::{Breakpoint, ConsoleKind};
use ide_dap::{EvaluateContext, FrameId, TestProgram, ThreadId};
use ide_ui_common::util::{main_after, main_soon};
use ide_ui_common::waiting::End;
use ide_ui_common::workbench::Panels;
use ide_ui_common::workspace_host::Workspace;
use objc2::DefinedClass;
use objc2::rc::Retained;

use crate::agents::Begun;
use crate::host::State;
use crate::model::Command;
use crate::panel::DebugPanel;
use crate::there::Place;

mod inspect;
mod words;

use inspect::Look;

/// How long `launch.json` may take to be read.
const READING: Duration = Duration::from_secs(10);
/// How long a session may take to end.
const ENDING: Duration = Duration::from_secs(10);
/// How many of the last lines of a console an ended session is told with.
const LAST_LINES: usize = 60;

/// Why something an agent asked for did not happen, for the agent to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub why: String,
    /// Whether it holds words of the project, its programs or an adapter, which are none of the editor's own.
    pub quotes: bool,
}

impl Refusal {
    pub fn new(why: &str) -> Refusal {
        Refusal {
            why: why.to_owned(),
            quotes: false,
        }
    }

    /// A reason that holds words from elsewhere.
    pub fn quoting(why: String) -> Refusal {
        Refusal { why, quotes: true }
    }
}

/// Takes the one answer an agent gets.
pub type Done = Box<dyn FnOnce(Result<String, Refusal>) + Send>;

/// Who asks and how it is answered.
pub struct Asked {
    /// The agent's key, by which its runs and sessions are its own.
    pub agent: String,
    /// How long the answer may wait for what was asked to happen.
    pub within: Duration,
    /// A path of this Mac as the agent names it.
    pub shown: Arc<dyn Fn(&Path) -> String + Send + Sync>,
    /// Whether the call was taken back, so that nothing starts any more.
    pub taken_back: Arc<dyn Fn() -> bool + Send + Sync>,
}

/// What to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// A launch configuration of the project, by its name.
    Configuration(String),
    /// The program of this file, whose language is the second.
    File(std::path::PathBuf, String),
}

/// What to do with a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Continue,
    Over,
    Into,
    Out,
    Pause,
}

/// What of a session to look at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct View {
    pub session: Option<u64>,
    /// The thread, the one that stopped without it.
    pub thread: Option<i64>,
    /// The frame's place in the call stack, 0 the innermost.
    pub frame: usize,
    /// How many levels of variables.
    pub depth: usize,
    /// How many of the console's last lines.
    pub lines: usize,
}

fn panel(state: &State, window: Workspace) -> Result<Retained<DebugPanel>, Refusal> {
    window.parts_ready();
    crate::of(state, window).ok_or_else(|| Refusal::new("The project has no debugger."))
}

/// Whether a session may start now, else what is in the way.
fn may_start(panel: &DebugPanel) -> Result<(), Refusal> {
    let place = Place::of(panel);
    if !place.allowed() {
        return Err(Refusal::new(if place.is_remote() {
            "The user has not allowed this project to run programs on its server yet; ask them to allow it in the Debug panel."
        } else {
            "Programs only run in folders the user trusts; ask them to trust this one."
        }));
    }
    if panel.starts().is_under_way() {
        return Err(Refusal::new(
            "Another session is being started; try again once it runs.",
        ));
    }
    Ok(())
}

fn wait(
    panel: &DebugPanel,
    within: Duration,
    ready: impl Fn(&DebugPanel) -> bool + 'static,
    done: impl FnOnce(&DebugPanel, End) + 'static,
) -> u64 {
    let id = panel.ivars().agents.waiting.wait(ready, done);
    let handle = panel.handle();
    main_after(within, move || {
        handle.with(|panel| panel.ivars().agents.waiting.end(panel, id, End::Late));
    });
    id
}

/// Has `then` called once the launch configurations are read, or were not in time.
fn configured(panel: &DebugPanel, then: impl FnOnce(&DebugPanel) + 'static) {
    panel.configure();
    wait(
        panel,
        READING,
        |panel| panel.ivars().configurations.is_read(),
        move |panel, _| then(panel),
    );
    panel.ivars().agents.waiting.look(panel);
}

/// Starts `program` and says where it stopped, how it ended or, once the time is up, that it runs.
pub fn start(state: &State, window: Workspace, program: Program, asked: Asked, done: Done) {
    let panel = match panel(state, window).and_then(|panel| may_start(&panel).map(|()| panel)) {
        Ok(panel) => panel,
        Err(why) => return done(Err(why)),
    };
    match program {
        Program::File(file, language) => {
            begin(&panel, asked, done, move |panel| panel.debug_program(file, language));
        }
        Program::Configuration(name) => configured(&panel, move |panel| {
            let config = (panel.ivars().configurations.entries.borrow().iter())
                .find(|entry| entry.name == name)
                .map(|entry| entry.config.clone());
            let config = match config {
                Some(Ok(config)) if config.process_pick => {
                    return done(Err(Refusal::new(
                        "This configuration has the user pick a process; ask them to start it.",
                    )));
                }
                Some(Ok(config)) => config,
                Some(Err(why)) => {
                    let why = format!("This configuration cannot be used: {why}");
                    return done(Err(Refusal::quoting(why)));
                }
                None => return done(Err(Refusal::quoting(words::no_configuration(panel, &name)))),
            };
            // Another start may have begun while the file was read.
            match may_start(panel) {
                Ok(()) => begin(panel, asked, done, move |panel| panel.start_config(config)),
                Err(why) => done(Err(why)),
            }
        }),
    }
}

/// Debugs one test, named by the first of `test`, as [`start`] does a program.
pub fn start_test(state: &State, window: Workspace, test: (String, TestProgram), asked: Asked, done: Done) {
    match panel(state, window).and_then(|panel| may_start(&panel).map(|()| panel)) {
        Ok(panel) => begin(&panel, asked, done, move |panel| panel.debug_test(test.0, test.1)),
        Err(why) => done(Err(why)),
    }
}

fn begin(panel: &DebugPanel, asked: Asked, done: Done, start: impl FnOnce(&DebugPanel)) {
    if (asked.taken_back)() {
        return done(Err(Refusal::new("Cancelled.")));
    }
    let number = panel.ivars().agents.expect(&asked.agent);
    start(panel);
    panel.ivars().agents.settle_start();
    let ready = move |panel: &DebugPanel| match panel.ivars().agents.begun(number) {
        Some(Begun::Pending) => false,
        Some(Begun::Came(id)) => is_over(panel, id) || paused(panel, id).is_some(),
        Some(Begun::Failed(_)) | None => true,
    };
    wait(panel, asked.within, ready, move |panel, _| {
        match panel.ivars().agents.begun(number) {
            Some(Begun::Came(id)) => where_it_stands(panel, id, &asked, done),
            Some(Begun::Failed(why)) => done(Err(Refusal::quoting(format!(
                "It did not start: {why}\nIf a debug adapter is missing, the user can install it by starting this from the Debug panel."
            )))),
            Some(Begun::Pending) => done(Ok(
                "It is still being started, such as built; `debug_state` shows how it stands.".to_owned(),
            )),
            None => done(Err(Refusal::new("The user started another session meanwhile."))),
        }
    });
    panel.ivars().agents.waiting.look(panel);
}

/// Gives up the start `agent` waits for, if it is still under way.
pub fn give_up(state: &State, window: Workspace, agent: &str) {
    if let Some(panel) = crate::of(state, window)
        && panel.ivars().agents.starter().as_deref() == Some(agent)
    {
        panel.starts().stop_pending(&panel, crate::start::PENDING);
    }
}

/// The session the user or an agent started that `id` runs beneath.
fn top(panel: &DebugPanel, id: u64) -> u64 {
    panel.ivars().running.top_of(id)
}

fn is_over(panel: &DebugPanel, id: u64) -> bool {
    panel.read().session(id).is_none_or(|session| session.is_over())
}

/// The session that stopped, `id` or one beneath it, and its thread, once its call stack is there.
fn paused(panel: &DebugPanel, id: u64) -> Option<(u64, i64)> {
    let model = panel.read();
    model.sessions.iter().find_map(|session| {
        let thread = session.paused_thread().filter(|_| top(panel, session.id) == id)?;
        (session.thread(thread)?.frames.is_some()).then_some((session.id, thread))
    })
}

/// How often `id` and the sessions beneath it stopped so far.
fn stops(panel: &DebugPanel, id: u64) -> u64 {
    let model = panel.read();
    (model.sessions.iter())
        .filter(|session| session.id == id || top(panel, session.id) == id)
        .map(|session| panel.ivars().agents.stops(session.id))
        .sum()
}

/// The session `wanted`, else the newest of `agent`, else to `drive` none and to read the one in front.
fn choose(panel: &DebugPanel, agent: &str, wanted: Option<u64>, drive: bool) -> Result<u64, Refusal> {
    let model = panel.read();
    let owner = |id: u64| panel.ivars().agents.owner(id);
    if let Some(wanted) = wanted {
        if model.session(wanted).is_none() {
            return Err(Refusal::new(
                "There is no session with this number; `debug_state` lists them.",
            ));
        }
        let id = top(panel, wanted);
        if drive && owner(id).as_deref() != Some(agent) {
            return Err(Refusal::new(
                "You did not start this session, so you can look at it but not drive it.",
            ));
        }
        return Ok(id);
    }
    let own = (model.sessions.iter().rev())
        .filter(|session| !drive || !session.is_over())
        .find(|session| owner(session.id).as_deref() == Some(agent))
        .map(|session| session.id);
    let front = || {
        let current = model.current().filter(|_| !drive)?;
        Some(top(panel, current.id))
    };
    own.or_else(front)
        .ok_or_else(|| Refusal::new("You have no debug session; start one with `debug_start`."))
}

/// Answers with where the session `id` stands: the place and variables where it stopped, how it ended, or that it runs.
fn where_it_stands(panel: &DebugPanel, id: u64, asked: &Asked, done: Done) {
    let Some((session, thread)) = paused(panel, id) else {
        let mut told = words::session(panel, id);
        if is_over(panel, id) {
            told.push_str(&words::console(panel, id, LAST_LINES));
        } else {
            told.push_str("\nIt has not stopped yet; `debug_step` with `pause` stops it.");
        }
        return done(Ok(told));
    };
    let view = View {
        depth: 1,
        ..View::default()
    };
    let told = words::session(panel, session);
    inspect(panel, session, thread, &view, (told, String::new()), asked, done);
}

/// Answers with `around` a look at `thread` of `session`, which a worker takes.
fn inspect(
    panel: &DebugPanel,
    session: u64,
    thread: i64,
    view: &View,
    around: (String, String),
    asked: &Asked,
    done: Done,
) {
    let Some(session) = panel.ivars().running.get(session) else {
        return done(Err(Refusal::new("The session ended meanwhile.")));
    };
    let look = Look {
        session,
        thread: ThreadId(view.thread.unwrap_or(thread)),
        frame: view.frame,
        depth: view.depth,
        shown: Arc::clone(&asked.shown),
    };
    let started = ide_ui_common::util::spawn("agent-debug", move || {
        let (before, after) = around;
        done(look.told().map(|seen| format!("{before}\n{seen}{after}")));
    });
    if let Err(why) = started {
        ide_ui_common::diag::report("looking at a stopped program for an agent", why.0);
    }
}

/// Tells of every session, breakpoint and launch configuration, and of the session `view` names what it shows.
pub fn state(state: &State, window: Workspace, view: View, asked: Asked, done: Done) {
    let panel = match panel(state, window) {
        Ok(panel) => panel,
        Err(why) => return done(Err(why)),
    };
    configured(&panel, move |panel| {
        let overview = words::overview(panel, &asked);
        let id = match choose(panel, &asked.agent, view.session, false) {
            Ok(id) => id,
            Err(why) if view.session.is_some() => return done(Err(why)),
            Err(why) => return done(Ok(format!("{overview}\n\n{}", why.why))),
        };
        let console = words::console(panel, id, view.lines);
        match paused(panel, id) {
            Some((session, thread)) => {
                let told = format!("{overview}\n\n{}", words::session(panel, session));
                inspect(panel, session, thread, &view, (told, console), &asked, done);
            }
            None => done(Ok(format!("{overview}\n\n{}{console}", words::session(panel, id)))),
        }
    });
}

/// Lets a session of the agent go on as `step` says, and answers once it stopped again, ended or the time is up.
pub fn step(state: &State, window: Workspace, step: Step, view: View, asked: Asked, done: Done) {
    let found = panel(state, window).and_then(|panel| {
        let id = choose(&panel, &asked.agent, view.session, true)?;
        let stopped = paused(&panel, id);
        let goes = panel.read().sessions.iter().find_map(|session| {
            let runs = !session.is_paused() && !session.is_over() && top(&panel, session.id) == id;
            runs.then(|| (session.id, session.threads.first().map_or(1, |thread| thread.id)))
        });
        let target = match step {
            Step::Pause => goes.ok_or("The program has stopped already."),
            _ => stopped.ok_or("The program runs; stop it with `pause` first."),
        };
        Ok((panel, id, target.map_err(Refusal::new)?))
    });
    let (panel, id, (session, thread)) = match found {
        Ok(found) => found,
        Err(why) => return done(Err(why)),
    };
    let Some(session) = panel.ivars().running.get(session) else {
        return done(Err(Refusal::new("The session ended meanwhile.")));
    };
    let before = stops(&panel, id);
    let waits = wait(
        &panel,
        asked.within,
        move |panel| is_over(panel, id) || (stops(panel, id) > before && paused(panel, id).is_some()),
        move |panel, end| match end {
            End::Refused(why) => done(Err(Refusal::quoting(why))),
            End::Ready | End::Late => where_it_stands(panel, id, &asked, done),
        },
    );
    let handle = panel.handle();
    let refused = Box::new(move |answer: Result<(), ide_dap::Error>| {
        if let Err(error) = answer {
            let end = End::Refused(error.explain());
            main_soon(move || handle.with(|panel| panel.ivars().agents.waiting.end(panel, waits, end)));
        }
    });
    let thread = ThreadId(view.thread.unwrap_or(thread));
    match step {
        Step::Continue => session.resume(thread, refused),
        Step::Over => session.next(thread, refused),
        Step::Into => session.step_in(thread, refused),
        Step::Out => session.step_out(thread, refused),
        Step::Pause => session.pause(thread, refused),
    }
}

/// Evaluates `expression` in a frame of a stopped session of the agent; the session's console shows both.
pub fn evaluate(state: &State, window: Workspace, expression: String, view: View, asked: Asked, done: Done) {
    let found = panel(state, window).and_then(|panel| {
        let id = choose(&panel, &asked.agent, view.session, true)?;
        let (session, thread) = paused(&panel, id)
            .ok_or_else(|| Refusal::new("The program runs; values can be read only while it has stopped."))?;
        let frame = {
            let model = panel.read();
            let thread = (model.session(session)).and_then(|s| s.thread(view.thread.unwrap_or(thread)));
            let frames = thread.and_then(|thread| thread.frames.as_ref());
            frames.and_then(|frames| frames.get(view.frame)).map(|frame| frame.id)
        };
        let frame = frame.ok_or_else(|| Refusal::new("There is no such frame; `debug_state` lists them."))?;
        Ok((panel, session, FrameId(frame)))
    });
    let (panel, id, frame) = match found {
        Ok(found) => found,
        Err(why) => return done(Err(why)),
    };
    let Some(session) = panel.ivars().running.get(id) else {
        return done(Err(Refusal::new("The session ended meanwhile.")));
    };
    if let Some(console) = panel.console_for(id) {
        console.push(ConsoleKind::Input, &expression);
    }
    let (handle, depth) = (panel.handle(), view.depth);
    let started = ide_ui_common::util::spawn("agent-evaluate", move || {
        // Not as a line of the console, where some adapters take commands of their own.
        let answer = ide_dap::wait(|reply| {
            session.evaluate(&expression, Some(frame), EvaluateContext::Watch, reply);
        });
        let (kind, line, told) = match answer {
            Ok(value) => {
                let told = inspect::value(&session, &value, depth);
                (ConsoleKind::Result, value.result, Ok(told))
            }
            Err(error) => {
                let why = error.explain();
                (ConsoleKind::Error, why.clone(), Err(Refusal::quoting(why)))
            }
        };
        main_soon(move || {
            handle.with(|panel| {
                if let Some(console) = panel.console_for(id) {
                    console.push(kind, &line);
                }
            });
        });
        done(told);
    });
    if let Err(why) = started {
        ide_ui_common::diag::report("evaluating for an agent", why.0);
    }
}

/// Ends a session of the agent and the program it started.
pub fn stop(state: &State, window: Workspace, session: Option<u64>, asked: Asked, done: Done) {
    let panel = match panel(state, window) {
        Ok(panel) => panel,
        Err(why) => return done(Err(why)),
    };
    if session.is_none() && panel.ivars().agents.starter().as_deref() == Some(&asked.agent) {
        panel.starts().stop_pending(&panel, crate::start::PENDING);
        return done(Ok("The start is given up.".to_owned()));
    }
    let id = match choose(&panel, &asked.agent, session, true) {
        Ok(id) => id,
        Err(why) => return done(Err(why)),
    };
    wait(
        &panel,
        ENDING,
        move |panel| is_over(panel, id),
        move |panel, end| {
            let told = if end == End::Late {
                "The session was told to stop, but has not ended yet.".to_owned()
            } else {
                format!("{}{}", words::session(panel, id), words::console(panel, id, LAST_LINES))
            };
            done(Ok(told));
        },
    );
    panel.apply(vec![crate::model::Effect::Run(id, Command::Stop, 0)]);
}

/// Whether the agent may change breakpoints now, which every session gets.
fn may_change(panel: &DebugPanel, agent: &str) -> Result<(), Refusal> {
    let model = panel.read();
    let theirs = (model.sessions.iter())
        .filter(|session| !session.is_over())
        .any(|session| panel.ivars().agents.owner(top(panel, session.id)).as_deref() != Some(agent));
    if theirs {
        return Err(Refusal::new(
            "Someone else debugs in this project now, whose program your breakpoints would stop; try again once that session ended.",
        ));
    }
    Ok(())
}

/// Sets `breakpoint`, its line from 0, in place of one an agent set there.
pub fn set_breakpoint(
    state: &State,
    window: Workspace,
    breakpoint: Breakpoint,
    asked: &Asked,
) -> Result<String, Refusal> {
    let panel = panel(state, window)?;
    // One that starts is the agent's own or the user's, whose breakpoints are fixed by now.
    if panel.ivars().agents.starter().as_deref() != Some(&asked.agent) {
        may_change(&panel, &asked.agent)?;
    }
    let place = words::place(&breakpoint.path, breakpoint.line, asked);
    let path = breakpoint.path.clone();
    let effects = {
        let mut model = panel.model();
        if !model.breakpoints.set_by_agent(breakpoint) {
            return Err(Refusal::new(
                "The user set a breakpoint on this line, which stays as it is; sessions stop there already.",
            ));
        }
        model.breakpoints_changed(Some(path))
    };
    panel.apply(effects);
    Ok(format!(
        "Set at {place}. Take it away again when you are done; `debug_state` says whether a session could set it."
    ))
}

/// Takes away the breakpoint an agent set at `line`, from 0, of `path`.
pub fn clear_breakpoint(
    state: &State,
    window: Workspace,
    (path, line): (&Path, usize),
    asked: &Asked,
) -> Result<String, Refusal> {
    let panel = panel(state, window)?;
    let effects = {
        let mut model = panel.model();
        if !model.breakpoints.clear_by_agent(path, line) {
            return Err(Refusal::new(if model.breakpoints.at(path, line).is_some() {
                "The user set this breakpoint; only they take it away."
            } else {
                "There is no breakpoint on this line; `debug_state` lists them."
            }));
        }
        model.breakpoints_changed(Some(path.to_path_buf()))
    };
    panel.apply(effects);
    Ok(format!("Taken away at {}.", words::place(path, line, asked)))
}

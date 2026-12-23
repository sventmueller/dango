//! The `snappy-load` scenario (E317): typing into 10 000 lines, switching to a loaded tab and saving, each measured
//! alone and again while an AI tab beside the editor streams, a terminal beside it prints and language-server
//! diagnostics arrive, with main thread time, missed ticks, time to picture, the background's throughput and the
//! memory of the app and of the server reported apart. The stream and the diagnostics reach the app as their sources'
//! do, through the updates that wait for input (E331), and `together` sets each kind of input under load beside what
//! the background got through meanwhile and alone.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ide_core::system::physical_footprint;
use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
use ide_ui_agent::AgentTab;
use ide_ui_common::defer::{Key, Stats};
use ide_ui_common::workspace_host::WindowId;
use objc2::rc::Retained;
use objc2_app_kit::NSEventModifierFlags;

use super::{agent_perf, check, finish, give_up, helpers, snappy, snappy_typing};
use crate::editor::{self, EditorTextView};
use crate::window::{TabId, WindowController};
use ide_ui_terminal::probe::TerminalProbe;

mod actions;
mod together;

const SCENARIO: &str = "snappy-load";
const PROJECT: &str = "snappy-load-project";
/// The file typed into and saved, beside the AI tab and the terminal.
const TYPED: &str = "typed.rs";
/// The file of the other window tab, the loaded tab switched to.
const OTHER: &str = "other.rs";
/// How long a file may take to open and colour before the inputs start anyway.
const OPENED: Duration = Duration::from_secs(90);
/// How long the login shell may take to prompt.
const PROMPT: Duration = Duration::from_secs(25);
/// How long the background may take to get going before the inputs under load start anyway.
const WARM: Duration = Duration::from_secs(20);
/// The pause between two parts of a streamed answer, about a frame, as a fast model's tokens arrive.
const FEED_EVERY: Duration = Duration::from_millis(16);
/// A part of the streamed answer.
const CHUNK: &str =
    "Streaming **text** of an answer with `code`, a [link](https://example.com) and a list:\n\n- one\n- two\n\n";
/// The key of the streamed answer's updates, as a session's.
const STREAM: u64 = u64::MAX;
/// The pause between two sets of diagnostics, as a language server publishes them while the user types.
const LSP_EVERY: Duration = Duration::from_millis(100);
/// The diagnostics of each set, spread over the file.
const DIAGNOSTICS: usize = 500;
/// The shell loop of the terminal: numbered lines as fast as a build prints them, with a breath every hundred.
const PRINTING: &str = "i=0; while :; do i=$((i+1)); echo \"load $i of the output a build prints\"; \
                        [ $((i % 100)) -eq 0 ] && sleep 0.01; done\r";
const MIB: f64 = 1024.0 * 1024.0;

/// Whether the inputs run alone or under load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Alone,
    Loaded,
}

impl Phase {
    fn what(self) -> &'static str {
        match self {
            Phase::Alone => "alone",
            Phase::Loaded => "under load",
        }
    }
}

/// Where the background stood when a measured part began.
#[derive(Clone, Copy)]
struct Mark {
    at: Instant,
    answer: usize,
    line: u64,
    /// The sets of diagnostics applied.
    applied: usize,
}

/// The background sources while they run.
#[derive(Default)]
struct Load {
    running: Cell<bool>,
    /// The sets of diagnostics published.
    diagnostics: Cell<usize>,
    applied: Cell<usize>,
    /// The streamed text not yet taken in.
    pending: RefCell<String>,
    from: Cell<Option<Mark>>,
}

/// What `together` keeps: the rates alone, where the kind of input under way began, what it said, and each kind's
/// figures under load.
#[derive(Default)]
struct Together {
    alone: Cell<Option<together::Rates>>,
    from: Cell<Option<(Mark, Stats)>>,
    input: RefCell<String>,
    sections: RefCell<Vec<together::Section>>,
}

/// What the scenario works with, handed from step to step.
pub(super) struct Run {
    root: PathBuf,
    window: WindowId,
    typed: TabId,
    other: TabId,
    caret: usize,
    agent: Rc<AgentTab>,
    terminal: u64,
    load: Load,
    /// The values of the inputs alone, for the comparison under load.
    alone: RefCell<Vec<(&'static str, f64)>>,
    together: Together,
}

impl Run {
    fn controller(&self) -> Option<Retained<WindowController>> {
        crate::window::by_id(self.window)
    }

    fn editor(&self) -> Option<Retained<EditorTextView>> {
        editor::editor_for(&self.controller()?, &self.root.join(TYPED))
    }

    /// Notes what the kind of input under way came to, for `together`.
    fn said(&self, figures: String) {
        self.together.input.replace(figures);
    }

    /// Notes `value` of `what` alone, or says it beside the value under load.
    fn compared(&self, phase: Phase, what: &'static str, value: Duration) -> String {
        let ms = value.as_secs_f64() * 1000.0;
        match phase {
            Phase::Alone => {
                self.alone.borrow_mut().push((what, ms));
                String::new()
            }
            Phase::Loaded => self
                .alone
                .borrow()
                .iter()
                .find(|(name, _)| *name == what)
                .map_or_else(String::new, |(_, alone)| format!(" (alone {alone:.1} ms)")),
        }
    }
}

/// Runs `then` after `delay`, the pace of a person's input or of a background source, which the measurement is about.
fn pace(delay: Duration, then: impl FnOnce() + 'static) {
    helpers::after(delay, then);
}

/// Records `value` as `name` for `cargo xtask perf-compare`, in a timed run only.
fn record_value(name: &str, unit: &str, lower_is_better: bool, value: f64) {
    if snappy::timed_run() {
        ide_core::perf::value(name, unit, lower_is_better, value);
    }
}

pub(crate) fn run() {
    let typed = snappy_typing::ten_thousand_lines();
    let other = typed.replace("compute", "measure");
    let caret = snappy_typing::caret_in(&typed);
    helpers::open_project(
        SCENARIO,
        PROJECT,
        &[(TYPED, &typed), (OTHER, &other)],
        move |controller| {
            let root = helpers::root(PROJECT);
            controller.tabs().open_file(&root.join(OTHER));
            coloured(&root, OTHER, move || {
                coloured(&helpers::root(PROJECT), TYPED, move || arrange(controller, caret));
            });
        },
    );
}

/// Opens `file` and calls `then` once it is coloured and drawn.
fn coloured(root: &std::path::Path, file: &str, then: impl FnOnce() + 'static) {
    helpers::wait_for_editor(root, &root.join(file), move |view| {
        let Some(view) = view else {
            return give_up(SCENARIO, "the files to type into and to switch to open");
        };
        let probe = view.clone();
        helpers::wait_within(
            OPENED,
            move || probe.document().is_highlighted() && ide_ui_editor::probe::colours_painted(&probe),
            move |_| match view.window() {
                Some(window) => helpers::wait_drawn(&window, then),
                None => give_up(SCENARIO, "the editor is in a window"),
            },
        );
    });
}

/// Puts an AI tab beside the typed file and a terminal beside that, in the window tab the other file is not in.
fn arrange(controller: Retained<WindowController>, caret: usize) {
    let root = helpers::root(PROJECT);
    let key = |file: &str| controller.tabs().with_key(&root.join(file).to_string_lossy());
    let (Some(typed), Some(other)) = (key(TYPED), key(OTHER)) else {
        return give_up(SCENARIO, "both files open in tabs");
    };
    let before = controller.tabs().ids();
    let mut agent = None;
    crate::probe::open_beside(&controller, typed, || {
        agent = ide_ui_agent::probe::open_replay(&controller)
    });
    let Some(agent) = agent else {
        return give_up(SCENARIO, "an AI tab opens");
    };
    ide_ui_agent::probe::tab(&agent).feed(&agent_perf::history(1000));
    agent_perf::begin(&agent);
    let Some(agent_id) = controller.tabs().ids().into_iter().find(|id| !before.contains(id)) else {
        return give_up(SCENARIO, "the AI tab opens beside the typed file");
    };
    crate::probe::open_beside(&controller, agent_id, || {
        crate::terminal::open_tab(&controller, Some(&root))
    });
    let Some((terminal, _)) = ide_ui_terminal::probe::latest() else {
        return give_up(SCENARIO, "a terminal opens beside the AI tab");
    };
    // A split window tab takes in the window's other documents (E145), so the other file waits behind the typed one.
    let tabs = crate::probe::window_tab_ids(&controller);
    let together = |ids: &[TabId]| tabs.iter().any(|tab| ids.iter().all(|id| tab.contains(id)));
    check(
        "snappy-load: the typed file, the AI tab and the terminal split the window, which takes in the other file",
        tabs.len() == 1 && together(&[typed, agent_id, other]) && tabs[0].len() >= 4,
        format!("{tabs:?}"),
    );
    let run = Rc::new(Run {
        root,
        window: controller.id(),
        typed,
        other,
        caret,
        agent,
        terminal,
        load: Load::default(),
        alone: RefCell::default(),
        together: Together::default(),
    });
    helpers::wait_within(
        PROMPT,
        move || ide_ui_terminal::probe::view(terminal).is_some_and(|view| view.prompts() > 0),
        move |prompted| {
            check("snappy-load: the terminal's shell prompts", prompted, "");
            helpers::wait_windows_drawn(move || inputs(run, Phase::Alone, load));
        },
    );
}

/// Types, switches to the loaded tab and saves, in that order, then hands the memory read after them to `then`.
fn inputs(run: Rc<Run>, phase: Phase, then: fn(Rc<Run>, (bool, String))) {
    let (switching, saving, done) = (run.clone(), run.clone(), run.clone());
    together::begin(&run);
    actions::typing(run, phase, move || {
        together::end(&switching, phase, "typing");
        actions::switching(switching.clone(), phase, move || {
            together::end(&saving, phase, "switching to a loaded tab");
            actions::saving(saving.clone(), phase, move || {
                together::end(&done, phase, "saving");
                let memory = memory(&done, phase);
                then(done, memory);
            });
        });
    });
}

/// Puts the background load on once the inputs alone are measured, then measures them again.
fn load(run: Rc<Run>, memory: (bool, String)) {
    check(
        "snappy-load: the app's memory after the inputs alone is read",
        memory.0,
        memory.1,
    );
    start(&run);
    let probe = run.clone();
    helpers::wait_within(
        WARM,
        move || warmed(&probe),
        move |warm| {
            check(
                "snappy-load: the AI tab streams, the terminal prints and diagnostics arrive",
                warm,
                background(&run),
            );
            together::alone(run, |run| {
                run.load.from.set(Some(mark(&run)));
                inputs(run, Phase::Loaded, loaded);
            });
        },
    );
}

fn loaded(run: Rc<Run>, memory: (bool, String)) {
    let run = &run;
    let throughput = throughput(run);
    together::report(run);
    stop(run);
    check(
        "snappy-load: the background kept working while the inputs were measured",
        memory.0 && throughput.0,
        format!("{}; {}", throughput.1, memory.1),
    );
    // The typed file would otherwise ask whether to save it when the app quits.
    let _ = ide_ui_editor::probe::save_all();
    finish(SCENARIO);
}

/// Starts the AI tab's stream, the terminal's printing and the diagnostics.
fn start(run: &Rc<Run>) {
    run.load.running.set(true);
    if let Some(view) = ide_ui_terminal::probe::view(run.terminal) {
        view.type_text(PRINTING);
    }
    ide_ui_agent::probe::timeline(&run.agent).scroll_to_end();
    feed(run.clone());
    publish(run.clone());
}

fn stop(run: &Run) {
    run.load.running.set(false);
    if let Some(view) = ide_ui_terminal::probe::view(run.terminal) {
        view.press(0x08, "\u{3}", "c", NSEventModifierFlags::Control);
    }
}

/// Streams a part of the answer, which the tab takes in with whatever else arrived when its update's turn comes, as
/// a session's wake does.
fn feed(run: Rc<Run>) {
    if !run.load.running.get() {
        return;
    }
    run.load.pending.borrow_mut().push_str(CHUNK);
    if let Some(controller) = run.controller() {
        let streamed = run.clone();
        let take_in = move || {
            let text = streamed.load.pending.take();
            if !text.is_empty() {
                agent_perf::append(&streamed.agent, &text);
            }
        };
        crate::defer::put(controller.context(), Key::Session(STREAM), Box::new(take_in));
    }
    pace(FEED_EVERY, move || feed(run));
}

/// Publishes the next set of diagnostics, which replaces one not applied yet, as a language server's sets do.
fn publish(run: Rc<Run>) {
    if !run.load.running.get() {
        return;
    }
    if let Some(controller) = run.controller() {
        let round = run.load.diagnostics.get();
        run.load.diagnostics.set(round + 1);
        let key = Key::Diagnostics {
            folder: run.root.clone(),
            slot: 0,
            uri: TYPED.into(),
        };
        let applied = run.clone();
        let apply = move || {
            if let Some(view) = applied.editor() {
                ide_ui_lsp::probe::show_diagnostics(&*view, &diagnostics(round));
                applied.load.applied.set(applied.load.applied.get() + 1);
            }
        };
        crate::defer::put(controller.context(), key, Box::new(apply));
    }
    pace(LSP_EVERY, move || publish(run));
}

/// The `round`th set of diagnostics: one every twenty lines, a line further down each round.
fn diagnostics(round: usize) -> Vec<Diagnostic> {
    (0..DIAGNOSTICS)
        .map(|n| {
            let line = u32::try_from(n * 20 + round % 20).unwrap_or(0);
            Diagnostic {
                range: Range::new(Position::new(line, 8), Position::new(line, 13)),
                severity: Some(if n % 3 == 0 {
                    DiagnosticSeverity::ERROR
                } else {
                    DiagnosticSeverity::WARNING
                }),
                message: format!("value {n} is never read"),
                ..Diagnostic::default()
            }
        })
        .collect()
}

/// The length of the AI tab's live answer.
fn answer(tab: &AgentTab) -> usize {
    let thread = tab.view_snapshot();
    thread
        .entries(&ide_thread::Lane::Main)
        .last()
        .and_then(|entry| match &entry.kind {
            ide_thread::EntryKind::AgentMessage(message) => Some(message.markdown.len()),
            _ => None,
        })
        .unwrap_or(0)
}

/// The number of the last line the terminal's loop printed that its screen shows.
fn printed(terminal: u64) -> u64 {
    ide_ui_terminal::probe::view(terminal)
        .map(|view| view.visible_lines())
        .unwrap_or_default()
        .iter()
        .filter_map(|line| line.strip_prefix("load ")?.split(' ').next()?.parse().ok())
        .max()
        .unwrap_or(0)
}

fn mark(run: &Run) -> Mark {
    Mark {
        at: Instant::now(),
        answer: answer(&run.agent),
        line: printed(run.terminal),
        applied: run.load.applied.get(),
    }
}

fn warmed(run: &Run) -> bool {
    printed(run.terminal) >= 1000 && answer(&run.agent) >= 30 * CHUNK.len() && run.load.applied.get() >= 5
}

fn background(run: &Run) -> String {
    format!(
        "terminal at line {}, answer {} bytes, {} of {} sets of diagnostics applied",
        printed(run.terminal),
        answer(&run.agent),
        run.load.applied.get(),
        run.load.diagnostics.get()
    )
}

/// What each background source got through since the inputs under load began, recorded, and whether each moved.
fn throughput(run: &Run) -> (bool, String) {
    let Some(from) = run.load.from.get() else {
        return (false, "the background was not marked".into());
    };
    let now = mark(run);
    let seconds = now.at.duration_since(from.at).as_secs_f64().max(f64::EPSILON);
    let lines = now.line.saturating_sub(from.line) as f64 / seconds;
    let kilobytes = now.answer.saturating_sub(from.answer) as f64 / 1024.0 / seconds;
    let sets = now.applied.saturating_sub(from.applied) as f64 / seconds;
    record_value("load: under load, terminal output", "lines/s", false, lines);
    record_value("load: under load, AI answer streamed", "KB/s", false, kilobytes);
    record_value("load: under load, diagnostics applied", "sets/s", false, sets);
    (
        lines > 0.0 && kilobytes > 0.0 && sets > 0.0,
        format!(
            "over {seconds:.1} s the terminal printed {lines:.0} lines/s, the AI tab took {kilobytes:.1} KB/s and \
             {sets:.1} sets of {DIAGNOSTICS} diagnostics/s were applied"
        ),
    )
}

/// The physical footprint of the app and of the server after the inputs of `phase`, recorded, whether the app's was
/// read, and both for a check's detail.
fn memory(run: &Run, phase: Phase) -> (bool, String) {
    let app = physical_footprint(std::process::id()).map(|bytes| bytes as f64 / MIB);
    let server_pid = run
        .controller()
        .and_then(|controller| controller.context().server().status())
        .map(|status| status.pid);
    let server = server_pid.and_then(physical_footprint).map(|bytes| bytes as f64 / MIB);
    let said = |footprint: Option<f64>| footprint.map_or_else(|| "unread".to_string(), |mib| format!("{mib:.0} MiB"));
    if let Some(app) = app {
        record_value(&format!("load: {}, memory of the app", phase.what()), "MB", true, app);
    }
    if let Some(server) = server {
        record_value(
            &format!("load: {}, memory of the server", phase.what()),
            "MB",
            true,
            server,
        );
    }
    let server_said = match server_pid {
        Some(_) => said(server),
        None => "no server connected".to_string(),
    };
    (
        app.is_some(),
        format!("memory {}: app {}, server {server_said}", phase.what(), said(app)),
    )
}

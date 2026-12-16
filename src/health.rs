//! Hangs and unclean exits, all kept on this Mac (E355): the main thread's heartbeat and its watchdog, the mark of
//! this run that a normal quit removes, the report offered for an earlier run that ended without one, and the
//! verbose log of child processes the settings turn on. Nothing leaves the Mac unless the user sends the report.

mod report;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockRepairing;
use ide_core::liveness::Heartbeat;
use ide_core::settings::{Settings, keys};
use ide_core::unclean_exit::{self, Run, Sources};
use ide_process::{Ending, Event, Kind, ProcessId, ProcessInfo, Subscription, Supervisor};

use crate::context::AppContext;

/// What the app context keeps of the app's health.
#[derive(Default)]
pub(crate) struct Health {
    heartbeat: Arc<Heartbeat>,
    /// Whether the verbose log is on, as the settings say; the supervisor's listener reads it on other threads.
    verbose: Arc<AtomicBool>,
    lifecycle: RefCell<Option<Subscription>>,
}

/// Records the main thread's steps and callbacks and starts the watchdog; once, on the main thread.
pub(crate) fn watch_main_thread(cx: &AppContext, stall: Duration) {
    let heartbeat = &cx.health().heartbeat;
    ide_ui_common::util::stall::install(Arc::clone(heartbeat), stall);
    ide_core::liveness::watch(Arc::clone(heartbeat), ide_core::main_stack::MainThread::current());
}

/// Marks this run, follows the verbose log's setting and offers the report of an earlier run that ended without
/// quitting, once launching is done.
pub(crate) fn launched(cx: &AppContext) {
    follow_verbose_log(cx);
    let back = cx.back();
    let _ = ide_core::lane::UPKEEP.try_run(move || {
        let Some(me) = Run::me() else { return };
        let left = match unclean_exit::begin(&unclean_exit::folder(), me) {
            Ok(left) => left,
            Err(error) => return ide_core::diag::report("marking the run", error),
        };
        let Some(&last) = left.last() else { return };
        let Some(text) = unclean_exit::report(last, &Sources::of_app()) else {
            return ide_core::diag::report(
                "the last run",
                format_args!(
                    "process {} ended without quitting and left no panic or crash report",
                    last.pid
                ),
            );
        };
        if cfg!(feature = "selftest") && std::env::var_os("IDE_SELFTEST").is_some() {
            return;
        }
        crate::util::main_soon(move || {
            back.with(|cx| report::offer(cx, text));
        });
    });
}

/// Removes this run's mark at the end of a normal quit, on the quit's thread.
pub(crate) fn quit() {
    let Some(me) = Run::me() else { return };
    if let Err(error) = unclean_exit::end(&unclean_exit::folder(), me) {
        ide_core::diag::report("removing the run's mark", error);
    }
}

/// Writes the starts and ends of child processes to `app.log` while the setting is on.
fn follow_verbose_log(cx: &AppContext) {
    let health = cx.health();
    let verbose = Arc::clone(&health.verbose);
    verbose.store(Settings::load_user().get(&keys::VERBOSE_LOG), Ordering::Relaxed);
    let changed = Arc::clone(&verbose);
    ide_core::settings::on_change(move |_, names| {
        if names.iter().any(|name| name == keys::VERBOSE_LOG.declared().name) {
            changed.store(Settings::load_user().get(&keys::VERBOSE_LOG), Ordering::Relaxed);
        }
    });
    let running: Mutex<HashMap<ProcessId, ProcessInfo>> = Mutex::default();
    let subscription = Supervisor::global().subscribe(move |event| {
        let line = lifecycle_line(event, &mut running.lock_or_reset("running processes"));
        if let Some(line) = line.filter(|_| verbose.load(Ordering::Relaxed)) {
            ide_core::app_log::append("process", &line);
        }
    });
    *health.lifecycle.borrow_mut() = Some(subscription);
}

/// The line of the verbose log for `event`, keeping in `running` what the end of a process needs to name it.
fn lifecycle_line(event: &Event, running: &mut HashMap<ProcessId, ProcessInfo>) -> Option<String> {
    match event {
        Event::Started(info) => {
            running.insert(info.id, info.clone());
            Some(format!(
                "started {} {} (pid {})",
                kind_text(info.kind),
                info.label,
                info.pid
            ))
        }
        Event::Ended { id, ending } => {
            let info = running.remove(id)?;
            let lived = info.started.elapsed().unwrap_or_default().as_secs();
            Some(format!(
                "{} {} (pid {}) {} after {lived} s",
                kind_text(info.kind),
                info.label,
                info.pid,
                ending_text(*ending)
            ))
        }
    }
}

fn kind_text(kind: Kind) -> &'static str {
    match kind {
        Kind::Terminal => "terminal",
        Kind::LanguageServer => "language server",
        Kind::Agent => "agent",
        Kind::DevServer => "dev server",
        Kind::Git => "git",
        Kind::DebugAdapter => "debug adapter",
        Kind::Test => "test run",
        Kind::Tool => "tool",
        Kind::AgentCommand => "agent command",
        Kind::Gate => "gate",
    }
}

fn ending_text(ending: Ending) -> String {
    match ending {
        Ending::Code(code) => format!("exited with code {code}"),
        Ending::Signal(signal) => format!("ended by signal {signal}"),
        Ending::Unknown => "ended".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::LockIgnoringPoison;

    #[test]
    fn a_process_is_named_at_its_start_and_its_end() {
        let supervisor = Supervisor::new();
        let events: Arc<Mutex<Vec<Event>>> = Arc::default();
        let heard = Arc::clone(&events);
        let _subscription = supervisor.subscribe(move |event| heard.lock_ignoring_poison().push(event.clone()));
        let id = supervisor.register(4711, Kind::LanguageServer, "gopls");
        supervisor.forget(id);
        let events = events.lock_ignoring_poison().clone();
        let mut running = HashMap::new();
        let lines: Vec<Option<String>> = events.iter().map(|event| lifecycle_line(event, &mut running)).collect();
        assert_eq!(
            lines,
            [
                Some("started language server gopls (pid 4711)".to_string()),
                Some("language server gopls (pid 4711) ended after 0 s".to_string()),
            ]
        );
        assert_eq!(
            lifecycle_line(&events[1], &mut running),
            None,
            "an unknown process is left out"
        );
    }
}

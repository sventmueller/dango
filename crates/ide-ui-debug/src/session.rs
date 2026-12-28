//! Starting a session (from a launch configuration, as "debug the current program" or by attaching to a process) and
//! what its events do in the window. Starting runs what the folder configures, so it waits for the user's trust (E22);
//! no session starts by itself, also not after a restart (Review C18).

use ide_core::explain::Explained;
use ide_core::shell_quote::quote;
use ide_ui_common::workspace_host::{Notices, Tabs};

use ide_dap::persisted::ConsoleKind;
use ide_dap::{Adapters, Event, LaunchConfig, Request, Session, StartError};
use ide_process::Supervisor;
use objc2::DefinedClass;
use splat_i18n::{t, tf};

use super::model::session::{Caps, Origin, Session as Shown};
use super::panel::DebugPanel;
use super::start::{ENVIRONMENT_WAIT, PENDING};
use super::there::Place;
use ide_ui_common::util::main_soon;

impl DebugPanel {
    /// Brings the newest console tab to the front.
    pub(crate) fn show_console(&self) {
        let console = self.ivars().consoles.newest();
        if let (Some(tab), Some(controller)) = (console.and_then(|c| c.tab), self.controller()) {
            controller.select_tab_by_id(tab);
        }
    }

    /// Reads the configurations the first time the panel shows or a start needs them.
    pub fn configure(&self) {
        if !self.ivars().configurations.were_read() {
            super::chooser::load(self);
        }
    }

    /// Reads the configurations again if they were read before, as the folder's trust changed.
    pub(crate) fn configure_again(&self) {
        if self.ivars().configurations.were_read() {
            super::chooser::load(self);
        }
    }

    /// Debugs the file of the editor in front without a configuration: Rust after `cargo build`, Go by its package,
    /// Node and Python by the file itself.
    pub(crate) fn debug_current_program(&self) {
        let Some(controller) = self.controller() else { return };
        let Some(editor) = crate::host::host().front_editor(controller.id()) else {
            self.tell(t("Öffne zuerst die Datei des Programms, das du debuggen willst."));
            return;
        };
        let (Some(file), language) = editor else {
            self.tell(t("Die Datei ist noch nicht gesichert."));
            return;
        };
        let language = language.unwrap_or_default();
        self.debug_program(file, language);
    }

    /// Debugs the program of `file`, whose language is `language`.
    pub(crate) fn debug_program(&self, file: std::path::PathBuf, language: String) {
        let name = file
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        self.begin(
            name,
            Origin::Launched,
            move |adapters, root, server, trusted, cancel, line| {
                match server {
                    Some(server) => {
                        ide_dap::current_program_there(adapters, server, trusted, root, &file, &language, cancel, line)
                    }
                    None => ide_dap::current_program(adapters, root, trusted, &file, &language, cancel, line),
                }
                .map_err(|e| Explained::of(&e))
            },
        );
    }

    /// Debugs one test of the Tests panel, named `name`, with what `program` needs to run.
    pub(crate) fn debug_test(&self, name: String, program: ide_dap::TestProgram) {
        let title = name.clone();
        self.begin(
            name,
            Origin::Launched,
            move |adapters, _root, server, trusted, cancel, line| {
                match server {
                    Some(server) => {
                        ide_dap::test_program_there(adapters, server, trusted, &title, &program, cancel, line)
                    }
                    None => ide_dap::test_program(adapters, trusted, &title, &program, cancel, line),
                }
                .map_err(|e| Explained::of(&e))
            },
        );
    }

    pub(crate) fn start_config(&self, config: LaunchConfig) {
        let origin = match config.request {
            Request::Launch => Origin::Launched,
            Request::Attach => Origin::Attached,
        };
        self.begin(config.name.clone(), origin, move |_, _, _, _, _, _| Ok(config));
    }

    /// Starts a session named `name` with the configuration `make` returns, off the main thread.
    fn begin(
        &self,
        name: String,
        origin: Origin,
        make: impl FnOnce(
            &Adapters,
            &std::path::Path,
            Option<&std::sync::Arc<dyn ide_dap::There>>,
            bool,
            &ide_lsp::Cancel,
            &mut dyn FnMut(&str),
        ) -> Result<LaunchConfig, Explained>
        + Send
        + 'static,
    ) {
        let (panel, root) = (self.handle(), self.root().to_path_buf());
        let (trusted, server) = (Place::of(self).allowed(), Place::of(self).server());
        self.starts()
            .launch(self, name, origin, move |setup, cancel, line, events| {
                let env = ide_ui_common::workspace_host::environment_in(&root, ENVIRONMENT_WAIT, Some(cancel));
                let adapters = Adapters::new(Supervisor::global(), env);
                let config = make(&adapters, &root, server.as_ref(), trusted, cancel, line)?;
                let prepared = match &server {
                    Some(server) => ide_dap::prepare_there(&adapters, server, trusted, &root, config, cancel, line),
                    None => ide_dap::prepare(&adapters, &root, trusted, config, cancel, line),
                };
                let (adapter, config) = prepared.map_err(|e| {
                    if let StartError::Missing(m) = &e
                        && m.install == Some(ide_dap::Install::JsDebug)
                    {
                        let (panel, node) = (panel.clone(), m.needs == Some("node"));
                        main_soon(move || {
                            panel.with(|p| {
                                // An agent hears of it and tells the user instead.
                                if p.ivars().agents.starter().is_none() {
                                    js_debug::offer_js_debug(p, node);
                                }
                            });
                        });
                    }
                    Explained::of(&e)
                })?;
                main_soon(move || panel.with(|p| p.starts().adapter_asked(p)));
                Session::start(adapters.supervisor(), adapter, config, setup, events)
                    .map_err(|e| Explained::of(&StartError::Io(e)))
            });
    }

    /// Keeps `session` as one of the window's, beneath `parent` if the adapter started it under another.
    pub(super) fn register(&self, session: Session, parent: Option<u64>, name: &str, origin: Origin) {
        let id = session.id().get();
        if parent.is_none() {
            self.model().renumber(PENDING, id);
            self.ivars().agents.came(id);
        }
        if self.read().session(id).is_none() {
            self.model().started(Shown::new(id, name, origin));
        }
        let caps = caps_of(&session.capabilities(), Some(session.kind()), self.languages());
        if caps != Caps::default() {
            let effects = self.model().capabilities(id, caps);
            self.apply(effects);
        }
        self.ivars().running.add(session, parent);
    }

    /// The session `id` exists in the model, also when its first events come before its start returned.
    fn ensure(&self, id: u64) {
        if self.read().session(id).is_some() {
            return;
        }
        if self.starts().is_under_way() && self.read().session(PENDING).is_some() {
            self.model().renumber(PENDING, id);
            self.ivars().agents.came(id);
            if let Some(console) = self.ivars().consoles.waiting() {
                console.session.set(Some(id));
            }
            return;
        }
        let (name, origin) = self
            .starts()
            .session()
            .unwrap_or_else(|| (tf("Sitzung {}", &[&id.to_string()]), Origin::Launched));
        self.model().started(Shown::new(id, name, origin));
        if let Some(console) = self.ivars().consoles.waiting() {
            console.session.set(Some(id));
        }
    }

    /// What a session reports.
    pub(crate) fn event(&self, id: u64, event: Event) {
        self.ensure(id);
        let effects = match event {
            Event::Initialized(caps) | Event::Capabilities(caps) => {
                let kind = self.ivars().running.get(id).map(|s| s.kind());
                let caps = caps_of(&caps, kind, self.languages());
                self.model().capabilities(id, caps)
            }
            Event::Running => {
                self.model().continued(id);
                self.forget_values();
                Vec::new()
            }
            Event::Stopped(stop) => {
                let thread = stop
                    .thread
                    .map(|t| t.0)
                    .or_else(|| self.read().session(id).and_then(|s| s.threads.first().map(|t| t.id)));
                let reason = stop_reason(&stop.reason);
                self.ivars().agents.stopped(id);
                self.model().stopped(id, thread.unwrap_or(1), reason)
            }
            Event::Continued { .. } => {
                self.model().continued(id);
                self.forget_values();
                Vec::new()
            }
            Event::ThreadStarted(_) | Event::ThreadExited(_) => vec![super::model::Effect::Threads(id)],
            Event::Output(output) => {
                self.output(id, &output);
                return;
            }
            Event::Exited(code) => {
                if let Some(console) = self.console_for(id) {
                    console.push(
                        ConsoleKind::Note,
                        &tf("Das Programm endete mit Code {}.", &[&code.to_string()]),
                    );
                }
                return;
            }
            Event::RunInTerminal(request, answer) => {
                self.run_in_terminal(request, answer);
                return;
            }
            Event::Child(child) => {
                let name = tf(
                    "{} · {}",
                    &[
                        &self.read().session(id).map(|s| s.name.clone()).unwrap_or_default(),
                        child.name(),
                    ],
                );
                let origin = self.read().session(id).map_or(Origin::Launched, |s| s.origin);
                self.register(child, Some(id), &name, origin);
                Vec::new()
            }
            Event::Invalidated => self.invalidated(id),
            Event::Ended(end) => {
                self.forget_values();
                self.ended(id, &end);
                Place::of(self).ended_there();
                Vec::new()
            }
            Event::BreakpointsSet {
                path,
                lines,
                breakpoints,
            } => self.model().breakpoints_set(&path, &lines, &breakpoints),
            Event::Breakpoint(breakpoint) => {
                if !self.model().breakpoints.changed(&breakpoint) {
                    return;
                }
                Vec::new()
            }
            Event::Program(_) | Event::Stopping => return,
        };
        self.apply_soon(effects, true);
    }

    fn output(&self, id: u64, output: &ide_dap::Output) {
        let Some(console) = self.console_for(id) else { return };
        match output.category {
            ide_dap::OutputCategory::Stdout => console.push(ConsoleKind::Output, &output.text),
            ide_dap::OutputCategory::Stderr => console.push(ConsoleKind::Error, &output.text),
            _ => console.push_message(&output.text),
        }
    }

    /// Values shown are out of date: the stopped thread's stack is asked for again.
    fn invalidated(&self, id: u64) -> Vec<super::model::Effect> {
        let thread = self.read().session(id).and_then(|s| s.paused_thread());
        match thread {
            Some(thread) => vec![
                super::model::Effect::Threads(id),
                super::model::Effect::Stack(id, thread),
            ],
            None => Vec::new(),
        }
    }

    fn ended(&self, id: u64, end: &ide_dap::End) {
        let problem = end_problem(&end.reason);
        self.model().ended(id, end.exit_code, problem.clone());
        let console = self.console_for(id);
        let parent = self.ivars().running.parent_of(id);
        self.ivars().running.remove(id);
        if parent.is_none()
            && let Some(console) = console
        {
            if let Some(problem) = &problem {
                console.push(ConsoleKind::Error, &format!("{problem}\n"));
            }
            console.finish(t("Beendet"));
        }
        if let Some(problem) = problem {
            self.tell(&problem);
        }
        self.refresh_soon(true);
    }

    /// Runs the program in a terminal tab as the adapter asks; it belongs to that terminal.
    fn run_in_terminal(&self, request: ide_dap::TerminalRequest, answer: ide_dap::TerminalAnswer) {
        let Some(controller) = self.controller() else {
            return answer.failed(ide_dap::Refusal::WindowClosed);
        };
        crate::host::host().open_running(
            controller.id(),
            &request.cwd,
            terminal_line(&request.env, &request.args),
            Box::new(move |shell| match shell {
                Some(pid) => answer.started(None, Some(pid)),
                None => answer.failed(ide_dap::Refusal::TerminalNotStarted),
            }),
        );
    }

    /// Tells the user `text` at the foot of the window.
    pub(super) fn tell(&self, text: &str) {
        if let Some(controller) = self.controller() {
            controller.show_notice(text);
        }
    }
}

/// The shell line that runs `args` with the variables `env` set, or removed where `None`, in place of the shell.
fn terminal_line(env: &[(String, Option<String>)], args: &[String]) -> String {
    let mut line = String::new();
    for (name, value) in env {
        match value {
            Some(value) => line.push_str(&format!("export {name}={}; ", quote(value))),
            None => line.push_str(&format!("unset {name}; ")),
        }
    }
    line.push_str("exec ");
    line.push_str(&args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "));
    line.push('\n');
    line
}

/// What went wrong when a session ended for `reason`, for the console and the window's notice.
fn end_problem(reason: &ide_dap::EndReason) -> Option<String> {
    match reason {
        ide_dap::EndReason::Failed(why) => Some(why.clone()),
        ide_dap::EndReason::AdapterCrashed { stderr, .. } => {
            Some(tf("Der Debug-Adapter ist abgestürzt. {}", &[stderr.trim()]))
        }
        ide_dap::EndReason::Finished | ide_dap::EndReason::Stopped => None,
    }
}

/// What the model keeps of the capabilities of an adapter of `kind`, with the exception filters for `languages`.
fn caps_of(caps: &ide_dap::Capabilities, kind: Option<ide_dap::AdapterKind>, languages: ide_dap::Languages) -> Caps {
    let filters = match kind {
        Some(kind) => ide_dap::offered_filters(kind, caps, languages),
        None => caps
            .exception_filters
            .iter()
            .filter(|f| languages.fits(&f.filter))
            .cloned()
            .collect(),
    };
    let mut kept = Caps::default()
        .with_set_variable(caps.set_variable)
        .with_set_expression(caps.set_expression)
        .with_completions(caps.completions);
    kept.restart = caps.restart;
    kept.terminate = caps.terminate;
    kept.conditions = caps.conditional_breakpoints;
    kept.hit_conditions = caps.hit_conditional_breakpoints;
    kept.log_points = caps.log_points;
    kept.hover_values = caps.evaluate_for_hovers;
    kept.exception_filters = filters
        .iter()
        .map(|f| (f.filter.clone(), f.label.clone(), f.default))
        .collect();
    kept
}

/// The protocol's word for why the program stopped, which the panel says in the user's language.
fn stop_reason(reason: &ide_dap::StopReason) -> &str {
    match reason {
        ide_dap::StopReason::Step => "step",
        ide_dap::StopReason::Breakpoint => "breakpoint",
        ide_dap::StopReason::Exception => "exception",
        ide_dap::StopReason::Pause => "pause",
        ide_dap::StopReason::Entry => "entry",
        ide_dap::StopReason::FunctionBreakpoint => "function breakpoint",
        ide_dap::StopReason::DataBreakpoint => "data breakpoint",
        ide_dap::StopReason::Other(other) => other,
    }
}

mod js_debug;
#[cfg(test)]
mod tests;

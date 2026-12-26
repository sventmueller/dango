//! The controller of the debugger: carries out what the model returns, by asking the session's adapter through
//! `ide_dap` and by acting in the window, and hands the answers, which arrive on other threads, back to the model on
//! the main thread by the panel's id (Review C11).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_core::LockIgnoringPoison;
use ide_dap::{EvaluateContext, FrameId, SourceBreakpoint, ThreadId};
use objc2::DefinedClass;
use splat_i18n::{t, tf};

use super::console::ConsoleTab;
use super::host::with_panel;
use super::model::{Command, Effect};
use super::panel::DebugPanel;
use ide_ui_common::util::main_soon;

impl DebugPanel {
    /// Carries out `effects` and shows the model again.
    pub(crate) fn apply(&self, effects: Vec<Effect>) {
        for effect in effects {
            self.carry_out(effect);
        }
        self.refresh();
    }

    /// Carries out `effects` and shows the model again soon, the panel's list only with `panel`.
    pub(crate) fn apply_soon(&self, effects: Vec<Effect>, panel: bool) {
        for effect in effects {
            self.carry_out(effect);
        }
        self.refresh_soon(panel);
    }

    fn carry_out(&self, effect: Effect) {
        match effect {
            Effect::Threads(id) => super::asks::threads(self, id),
            Effect::Stack(id, thread) => super::asks::stack(self, id, thread),
            Effect::Scopes {
                session,
                frame,
                generation,
            } => super::asks::scopes(self, session, frame, generation),
            Effect::Children {
                session,
                reference,
                path,
                generation,
            } => super::asks::children(self, session, reference, path, generation),
            Effect::Watch {
                session,
                frame,
                expression,
                generation,
            } => super::asks::watch(self, session, frame, expression, generation),
            Effect::Reveal { path, line } => self.reveal(&path, line),
            Effect::SendBreakpoints(path) => self.send_breakpoints(&path),
            Effect::SendExceptionFilters => {
                let filters = self.read().enabled_filters();
                for session in self.ivars().running.top() {
                    let id = session.id().get();
                    session.set_exception_filters(filters.clone(), super::asks::taken(self.id(), id));
                }
            }
            Effect::SetValue {
                session,
                frame,
                target,
                value,
                generation,
            } => super::values::ask_set_value(self, session, frame, target, &value, generation),
            Effect::Run(id, command, thread) => self.run_on(id, command, thread),
            Effect::Save => self.save(),
        }
    }

    /// Keeps what the project keeps of debugging, unless the app is quitting (E64: nothing is written from then on).
    fn save(&self) {
        if ide_ui_common::workbench::is_quitting() {
            return;
        }
        let kept = self.read().kept();
        let root = self.root().to_path_buf();
        let save = move || {
            if let Err(error) = ide_dap::persisted::save(&root, &kept) {
                ide_ui_common::diag::report("saving breakpoints", &error);
                let why = ide_core::explain::Explain::explain(&error);
                main_soon(move || {
                    if let Some(mtm) = ide_core::main_thread::marker() {
                        ide_ui_common::alert::notice(
                            mtm,
                            "unsaved-breakpoints",
                            t("Die Haltepunkte ließen sich nicht sichern."),
                            &why,
                        );
                    }
                });
            }
        };
        // The disk lane keeps the order of the saves, and a quit waits for what it holds.
        let job = std::sync::Arc::new(std::sync::Mutex::new(Some(save)));
        let queued = job.clone();
        let sent = ide_core::lane::DISK.try_run(move || {
            if let Some(save) = queued.lock_ignoring_poison().take() {
                save();
            }
        });
        if sent.is_err()
            && let Some(save) = job.lock_ignoring_poison().take()
        {
            save();
        }
    }

    /// The breakpoints of `path` as the adapter takes them, lines from 1.
    pub(crate) fn source_breakpoints(&self, path: &Path) -> Vec<SourceBreakpoint> {
        self.read()
            .breakpoints
            .for_adapter(path)
            .into_iter()
            .map(|b| SourceBreakpoint {
                line: u32::try_from(b.line + 1).unwrap_or(u32::MAX),
                column: None,
                condition: b.condition,
                hit_condition: b.hit_condition,
                log_message: b.log_message,
            })
            .collect()
    }

    fn send_breakpoints(&self, path: &Path) {
        let breakpoints = self.source_breakpoints(path);
        for session in self.ivars().running.top() {
            let id = session.id().get();
            session.set_breakpoints(path, breakpoints.clone(), super::asks::taken(self.id(), id));
        }
    }

    /// Sends session `id`, which started with `given`, what the user changed meanwhile, as while the program was built.
    pub(super) fn catch_up(&self, id: u64, given: &ide_dap::Setup) {
        let Some(session) = self.ivars().running.get(id) else {
            return;
        };
        let now = self.setup();
        for (path, breakpoints) in now.breakpoints_since(given) {
            session.set_breakpoints(&path, breakpoints, super::asks::taken(self.id(), id));
        }
        if now.exception_filters != given.exception_filters
            && let Some(filters) = now.exception_filters
        {
            session.set_exception_filters(filters, super::asks::taken(self.id(), id));
        }
    }

    fn run_on(&self, id: u64, command: Command, thread: i64) {
        // An adapter's child sessions belong to the one the user started, which ends them and its adapter with it.
        let id = if command == Command::Stop {
            self.ivars().running.top_of(id)
        } else {
            id
        };
        let Some(session) = self.ivars().running.get(id) else {
            if command == Command::Stop {
                self.starts().stop_pending(self, id);
            }
            return;
        };
        let thread = ThreadId(thread);
        let panel = self.id();
        let failed = move |result: Result<(), ide_dap::Error>| {
            if let Err(error) = result {
                main_soon(move || {
                    with_panel(panel, |p| {
                        p.note_failure(id, &ide_core::explain::Explain::explain(&error))
                    })
                });
            }
        };
        match command {
            Command::Continue => session.resume(thread, Box::new(failed)),
            Command::StepOver => session.next(thread, Box::new(failed)),
            Command::StepInto => session.step_in(thread, Box::new(failed)),
            Command::StepOut => session.step_out(thread, Box::new(failed)),
            Command::Restart => session.restart(Box::new(failed)),
            Command::Stop => session.stop(),
            Command::ToggleBreakpoints | Command::ClearBreakpoints => {}
        }
    }

    /// A request failed: the console of its session says so.
    pub(super) fn note_failure(&self, id: u64, why: &str) {
        if let Some(console) = self.console_for(id) {
            console.push(ide_dap::persisted::ConsoleKind::Error, &format!("{why}\n"));
        }
    }

    pub(super) fn stack_came(&self, id: u64, thread: i64, frames: Vec<super::model::session::Frame>) {
        let paused_here = self.read().session(id).and_then(|s| s.paused_thread()) == Some(thread);
        let effects = self.model().stack(id, thread, frames);
        if paused_here {
            // The paused frame's row is selected right away, so the list has to hold it first.
            self.apply(effects);
            self.select_paused_frame();
            self.announce_stop();
        } else {
            self.apply_soon(effects, true);
        }
    }

    /// Says where the program stopped, for VoiceOver (E101).
    fn announce_stop(&self) {
        let words = {
            let model = self.read();
            let Some(frame) = model.paused_at() else { return };
            let place = frame
                .path
                .as_deref()
                .map(|p| super::rows::place(p, frame.line))
                .unwrap_or_else(|| frame.name.clone());
            let reason = model.current().map(super::rows::phase_words).unwrap_or_default();
            tf("{} in {}", &[&reason, &place])
        };
        if let Some(controller) = self.controller() {
            ide_ui_common::panel::announce(controller.mtm(), &words);
        }
    }

    /// Evaluates `expression` for the hover in the selected frame; `then` gets its value on the main thread. Whether
    /// it asked.
    pub fn evaluate_for_hover(&self, expression: &str, then: impl FnOnce(String) + Send + 'static) -> bool {
        let Some((id, frame)) = self.read().frame().map(|(id, frame)| (id, frame.id)) else {
            return false;
        };
        let Some(session) = self.ivars().running.get(id) else {
            return false;
        };
        session.evaluate(
            expression,
            Some(FrameId(frame)),
            EvaluateContext::Hover,
            Box::new(move |answer| {
                if let Ok(value) = answer {
                    main_soon(move || then(value.result));
                }
            }),
        );
        true
    }

    /// Shows `line` of `path` in an editor, as the session stopped there or the user chose a frame.
    fn reveal(&self, path: &Path, line: usize) {
        let Some(controller) = self.controller() else { return };
        let (window, path) = (controller.id(), path.to_path_buf());
        ide_ui_common::disk::asked(
            &ide_core::lane::READS,
            "looking for the file a program stopped in",
            move || path.is_file().then_some(path),
            move |there| {
                if let Some(path) = there {
                    crate::host::host().reveal_line(window, &path, line);
                }
            },
        );
    }

    /// Closes the value popovers of the window's editors, which speak of a frame that is gone once the program runs
    /// on.
    pub(crate) fn forget_values(&self) {
        if let Some(window) = self.controller() {
            crate::host::host().forget_values(window.id());
        }
    }

    /// The console session `id` writes to: its own, or that of the session it runs beneath.
    pub(crate) fn console_for(&self, id: u64) -> Option<Rc<ConsoleTab>> {
        if let Some(console) = self.ivars().consoles.of_session(id) {
            return Some(console);
        }
        self.console_for(self.ivars().running.parent_of(id)?)
    }

    /// The files with breakpoints, each with what the adapter gets.
    pub(crate) fn setup(&self) -> ide_dap::Setup {
        let files: Vec<PathBuf> = self.read().breakpoints.files();
        let mut setup = ide_dap::Setup::default();
        for path in files {
            let breakpoints = self.source_breakpoints(&path);
            if !breakpoints.is_empty() {
                setup.breakpoints.insert(path, breakpoints);
            }
        }
        let model = self.read();
        if !model.filters.is_empty() {
            setup.exception_filters = Some(model.enabled_filters());
        }
        setup
    }

    /// Stops every session of the window, as it closes.
    pub(crate) fn end_all(&self) {
        for session in self.ivars().running.all() {
            session.stop();
        }
        self.starts().stop();
    }
}

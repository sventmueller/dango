//! An agent tab of Claude without its window, for tests that drive a tab's prompts through a registry in another
//! process: the same state and [`crate::flow`] as the tab in a window, with what the window would show kept to read
//! back. Its answers come on the thread that runs it, so whoever drives it hands them over there.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use ide_session::{Launch, SessionId};
use ide_thread::{Thread, ThreadId, UserMessage};

use crate::driven::Driven;
use crate::flow::{self, Back, Route, Shell};
use crate::model::State;
use crate::model::outbox::{self, Draft, Stage};
use crate::source::{Problem, Source};
use crate::{Agent, Link, Sessions};

/// Makes the launch of the tab's session from the agent's id of the conversation it resumes.
pub type Launcher = Box<dyn Fn(Option<String>) -> Launch>;

/// What the window would have shown the user.
#[derive(Debug, Clone, Default)]
pub struct Shown {
    /// The messages that went back to the composer, in their order.
    pub given_back: Vec<UserMessage>,
    pub notices: Vec<String>,
    /// How often the tab started its session.
    pub starts: usize,
    /// Why a start failed.
    pub failed: Vec<String>,
}

/// An agent tab of Claude on `sessions`, its outbox in a file of its own.
pub struct Headless {
    state: RefCell<State>,
    me: Weak<Headless>,
    sessions: Rc<dyn Sessions>,
    launch: Launcher,
    file: PathBuf,
    /// Whether the user looks at the tab.
    front: Cell<bool>,
    trusted: Cell<bool>,
    /// Whether the server lost the tab's session (F1).
    lost: Cell<bool>,
    /// Whether the session waits to start until the tab comes to the front or gets a prompt.
    deferred: Cell<bool>,
    shown: RefCell<Shown>,
}

impl Headless {
    /// The tab of thread `thread` in `cwd`, with what the outbox `file` kept from before taken back as after a
    /// restart of the app (E429); its session starts with [`Headless::start`].
    pub fn open(
        thread: ThreadId,
        cwd: PathBuf,
        sessions: Rc<dyn Sessions>,
        launch: Launcher,
        file: PathBuf,
    ) -> Rc<Self> {
        let thread = Arc::new(Thread::new(thread, "claude", cwd));
        let state = State::new(&Agent::Claude, Source::Idle, thread, crate::AgentChoice::default());
        let tab = Rc::new_cyclic(|me| Headless {
            state: RefCell::new(state),
            me: me.clone(),
            sessions,
            launch,
            file,
            front: Cell::new(false),
            trusted: Cell::new(true),
            lost: Cell::new(false),
            deferred: Cell::new(false),
            shown: RefCell::default(),
        });
        if let Some(saved) = outbox::read(&tab.file) {
            let (give_back, _) = tab.state.borrow_mut().restore_outbox(saved);
            for message in &give_back {
                tab.give_back(message);
            }
        }
        tab.save_outbox();
        tab
    }

    /// Starts the tab's session as the launcher of a tab in a window does, resuming its conversation; in a folder the
    /// user does not trust nothing starts (E441).
    pub fn start(&self) {
        self.deferred.set(false);
        if !self.trusted.get() {
            self.state.borrow_mut().set_problem(Some(Problem::NotTrusted));
            return;
        }
        self.lost.set(false);
        let before = self.state.borrow_mut().start();
        before.end();
        self.shown.borrow_mut().starts += 1;
        let (resume, thread) = {
            let state = self.state.borrow();
            let thread = state.thread().clone();
            let resume = (thread.session().map(str::to_string)).or_else(|| state.resume().map(|r| r.session.clone()));
            (resume, thread)
        };
        let mut launch = (self.launch)(resume);
        {
            let state = self.state.borrow();
            let picks = state.picks();
            launch.choices.mode = Some(crate::plan_plus::wire(picks.mode()).to_string());
            launch.model = picks.model().map(str::to_string);
            launch.effort = picks.effort().map(str::to_string);
        }
        launch.thread = Some((*thread).clone());
        launch.trusted = true;
        let back = self.back();
        Driven::start_then(&self.sessions, launch, move |started| {
            let Some(tab) = back() else {
                if let Ok((driven, _)) = started {
                    driven.leave();
                }
                return;
            };
            match started {
                Ok((driven, first)) => {
                    flow::run(&*tab, driven);
                    if let Some(first) = first {
                        tab.state.borrow_mut().absorbed(first.thread);
                    }
                    tab.send_queued();
                }
                Err(error) => {
                    tab.shown.borrow_mut().failed.push(error.to_string());
                    let replaced = tab.state.borrow_mut().failed(Problem::Start(error.to_string()));
                    replaced.end();
                }
            }
        });
    }

    /// The user sends `message`: to the session now, into the turn that runs, or into the queue, as a tab in a window
    /// does.
    pub fn dispatch(&self, message: UserMessage) {
        let route = flow::route(&self.state.borrow());
        match route {
            Route::Deliver => flow::deliver(self, message),
            Route::Send => self.send_message(message),
            Route::Queue => {
                if !self.state.borrow().has_room(&message) {
                    return self.give_back(&message);
                }
                self.state.borrow_mut().enqueue(message);
                self.save_outbox();
                if self.deferred.get() || self.lost.get() {
                    self.start();
                }
            }
        }
    }

    /// Hands `message` to the tab's own session under a new id whatever its turn does, as the queue does once a turn
    /// ends.
    pub fn hand_over(&self, message: UserMessage) {
        let own = self.state.borrow().source().tab_session().cloned();
        let Some(own) = own else {
            return self.give_back(&message);
        };
        self.state.borrow_mut().begin_send();
        let prompt = ide_session::Prompt {
            message,
            ..ide_session::Prompt::default()
        };
        flow::hand_over(self, &own, prompt);
    }

    fn send_message(&self, message: UserMessage) {
        let own = self.state.borrow().source().tab_session().is_some();
        match own {
            true => self.hand_over(message),
            false => flow::deliver(self, message),
        }
    }

    /// Takes in what the session's feed holds for the tab.
    pub fn take_feed(&self) {
        let own = self.state.borrow().source().tab_session().cloned();
        let Some(batch) = own.and_then(|own| own.take()) else {
            return;
        };
        for signal in batch.signals {
            flow::heard(self, signal);
        }
        self.state.borrow_mut().absorbed(batch.thread);
    }

    /// The feed missed a batch whose signal may have said where the handed prompt stands, so the tab asks (E427).
    pub fn resynced(&self) {
        flow::ask_delivery(self);
    }

    /// The tab comes back after the app started again and waits to start its session until it comes to the front or
    /// gets a prompt, as a restored Claude tab does (E291).
    pub fn rest(&self) {
        self.deferred.set(true);
    }

    /// The registry reaches the session differently now (E425, E426).
    pub fn link_changed(&self) {
        flow::link_changed(self);
    }

    /// Asks after the prompts whose outcome stayed unclear, as the heartbeat does (E424).
    pub fn retry_unclear(&self) {
        if self.state.borrow().source().link().reaches() {
            flow::resend_unclear(self);
        }
    }

    /// The server runs the server's tab this tab shows again: one that lost its session joins it (F1).
    pub fn server_tab_runs(&self) {
        if self.lost.get() && !self.state.borrow().source().is_live() {
            self.start();
        }
    }

    /// The tab comes to the front; one that waited to start starts now.
    pub fn bring_to_front(&self) {
        self.front.set(true);
        if self.deferred.get() {
            self.start();
        }
    }

    /// The user picks `model` in the pill, as in a window.
    pub fn pick_model(&self, model: &str) {
        self.state.borrow().source().set_model(model);
        self.state.borrow_mut().pick_model(model.to_owned());
    }

    /// The user picks the effort `level` in the pill, as in a window.
    pub fn pick_effort(&self, level: &str) {
        self.state.borrow().source().set_effort(level);
        self.state.borrow_mut().pick_effort(level.to_owned());
    }

    /// The user picks `mode` in the pill, as in a window.
    pub fn pick_mode(&self, mode: &str) {
        self.state
            .borrow()
            .source()
            .set_mode(crate::plan_plus::wire(mode), |_| {});
        self.state.borrow_mut().pick_mode(mode.to_owned());
    }

    /// Whether the user trusts the tab's folder (E441).
    pub fn set_trusted(&self, trusted: bool) {
        self.trusted.set(trusted);
    }

    /// The tab closes and its session ends.
    pub fn close(&self) {
        let source = self.state.borrow_mut().end();
        source.end();
    }

    /// The registry's session the tab runs.
    pub fn session(&self) -> Option<SessionId> {
        self.state.borrow().source().tab_session().map(Driven::id)
    }

    pub fn link(&self) -> Link {
        self.state.borrow().source().link()
    }

    /// Whether the tab shows a running turn, its spinner.
    pub fn running(&self) -> bool {
        self.state.borrow().running()
    }

    /// Whether a session runs that takes the tab's prompts.
    pub fn is_live(&self) -> bool {
        self.state.borrow().source().is_live()
    }

    /// Whether the session waits to start until the tab comes to the front or gets a prompt.
    pub fn waits(&self) -> bool {
        self.deferred.get()
    }

    /// Whether the tab shows that its folder is not trusted.
    pub fn locked(&self) -> bool {
        matches!(self.state.borrow().problem(), Some(Problem::NotTrusted))
    }

    pub fn thread(&self) -> Arc<Thread> {
        self.state.borrow().thread().clone()
    }

    /// The texts of the prompts in the queue, in their order.
    pub fn queued(&self) -> Vec<String> {
        self.state.borrow().queue().iter().map(|m| m.text.clone()).collect()
    }

    /// The texts of the prompts handed out whose outcome is unclear.
    pub fn unclear(&self) -> Vec<String> {
        self.pending(Stage::Unclear)
    }

    /// The texts of the prompts handed out whose answer has not come.
    pub fn sending(&self) -> Vec<String> {
        self.pending(Stage::Sending)
    }

    fn pending(&self, stage: Stage) -> Vec<String> {
        let saved = self.state.borrow().outbox(Draft::default());
        (saved.pending.into_iter())
            .filter(|pending| pending.stage == stage)
            .map(|pending| pending.message.text)
            .collect()
    }

    /// Whether the session's driver holds a message of the tab before it goes out.
    pub fn handed(&self) -> bool {
        self.state.borrow().handed_turn().is_some()
    }

    pub fn shown(&self) -> Shown {
        self.shown.borrow().clone()
    }
}

impl Shell for Headless {
    fn state(&self) -> &RefCell<State> {
        &self.state
    }

    fn back(&self) -> Back<Self> {
        let me = self.me.clone();
        Box::new(move || me.upgrade())
    }

    fn app_ids(&self) -> bool {
        false
    }

    fn save_outbox(&self) {
        let saved = self.state.borrow().outbox(Draft::default());
        if let Err(error) = outbox::write(&self.file, &saved) {
            ide_core::diag::report("keeping the prompts that have not gone out", error);
        }
    }

    fn refresh_composer(&self) {
        self.save_outbox();
    }

    fn give_back(&self, message: &UserMessage) {
        self.shown.borrow_mut().given_back.push(message.clone());
    }

    fn not_sent(&self, _: &UserMessage) {}

    fn turn_started(&self) {}

    fn notice(&self, text: &str) {
        self.shown.borrow_mut().notices.push(text.to_owned());
    }

    fn show_link(&self) {}

    fn refresh(&self) {}

    fn lost(&self) {
        let Some(own) = self.state.borrow().source().tab_session().cloned() else {
            return;
        };
        let waiting = flow::lose(self, &own);
        self.lost.set(true);
        if flow::starts_now(waiting, self.front.get()) {
            self.start();
        } else {
            self.deferred.set(true);
        }
    }

    fn send_queued(&self) {
        let Some(next) = self.state.borrow_mut().next_queued() else {
            return;
        };
        self.save_outbox();
        self.send_message(next);
    }
}

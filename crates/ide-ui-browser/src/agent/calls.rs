//! A call of an agent from its start to its one answer: asking whether the page's site is still allowed, running its
//! script, and waiting for the page to settle. What each kind of call does in between is in `doing`.

use std::path::PathBuf;

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker};

use super::cookies::Storage;
use super::emulate::Emulation;
use super::network::Mock;
use super::page::{Script, cut};
use super::picture::{Picture, Shot};
use super::site::{self, Place};
use super::view::AgentView;
use super::wait::{STEP, Seen, Turn, Wait};
use super::{Caller, Fault, Page};
use crate::web;
use ide_ui_common::back::Back;
use ide_ui_common::util::main_after;
use ide_ui_common::workspace_host::Tabs;

/// What an agent asks of its tab.
pub(super) enum Work {
    Load(String),
    Go(Step),
    /// A script that lists the page's elements.
    Read(Script),
    /// A script that clicks or types.
    Act(Script),
    /// A script whose answer is the call's.
    Tell(Script),
    /// An agent's own script, in the two forms it may have.
    Evaluate(Box<[Script; 2]>),
    Wait(Sought),
    Picture {
        shot: Shot,
        keeps: bool,
    },
    Pdf,
    Console,
    /// The requests whose address holds `filter`, or all of `request`.
    Traffic {
        filter: String,
        request: String,
    },
    Mocks(Mocking),
    Emulate(Emulation),
    Store(Storage),
    Upload {
        element: String,
        files: Files,
    },
}

/// Where a page goes in its history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
    Reload,
}

/// What a call waits for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sought {
    /// The page shows it.
    pub text: String,
    /// The page no longer shows it.
    pub gone: String,
    /// How long at most, or without a text exactly.
    pub seconds: u32,
}

/// What changes about the answers in the server's place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mocking {
    Add(Mock),
    List,
    Clear,
}

/// Files a page of the site `origin` gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Files {
    pub(super) origin: String,
    pub(super) paths: Vec<PathBuf>,
}

/// What a call answers.
pub(super) enum Reply {
    Page(Page),
    Text(String),
    Picture(Picture),
}

impl Reply {
    pub(super) fn page(self) -> Result<Page, Fault> {
        match self {
            Reply::Page(page) => Ok(page),
            _ => Err(Fault::NoPage),
        }
    }

    pub(super) fn text(self) -> Result<String, Fault> {
        match self {
            Reply::Text(text) => Ok(text),
            _ => Err(Fault::NoPage),
        }
    }

    pub(super) fn picture(self) -> Result<Picture, Fault> {
        match self {
            Reply::Picture(picture) => Ok(picture),
            _ => Err(Fault::Picture),
        }
    }
}

pub(super) type Finish = Box<dyn FnOnce(Result<Reply, Fault>)>;

/// What a call expects of the page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// To show another address.
    Loads,
    /// To go where a click or a text leads, if anywhere.
    Acts,
    /// To show or hide a text some time.
    Waits,
    /// To stay as it is.
    Looks,
}

/// A call under way.
pub(super) struct Call {
    pub(super) number: u64,
    errand: String,
    wait: Wait,
    kind: Kind,
    /// The pages the tab had shown as the call began.
    pages: u64,
    /// What happened beside the page, for the agent to know.
    notes: Vec<String>,
    /// The tabs its pages opened, by their ids.
    opened: Vec<u64>,
    /// A download began.
    saves: bool,
    /// The answer of an agent's script, once the page settled after it.
    said: Option<String>,
    /// What a page that asks for files gets, until it asked.
    upload: Option<Files>,
    finish: Finish,
}

/// The most notes of one call.
const NOTES: usize = 20;

/// Has the call `number` look at its page every `STEP` until it is answered.
fn look_later(view: &AgentView, number: u64) {
    let back = Back::new(view.agents(), MainThreadMarker::from(view));
    main_after(STEP, move || {
        back.with(|agents| {
            if let Some(view) = agents.calling(number) {
                view.look(number);
            }
        });
    });
}

impl AgentView {
    /// The number of the call under way.
    pub(super) fn call(&self) -> Option<u64> {
        self.ivars().call.borrow().as_ref().map(|call| call.number)
    }

    pub(super) fn start(&self, caller: &Caller, work: Work, finish: Finish) {
        if self.call().is_some() {
            return finish(Err(Fault::Busy));
        }
        self.allow_by(caller.allow.clone());
        self.ivars().shield.spare(caller.ports.clone());
        self.make_room();
        let number = self.agents().next_call();
        let (kind, wait) = match &work {
            Work::Load(_) | Work::Go(_) => (Kind::Loads, Wait::load()),
            Work::Act(_) | Work::Evaluate(_) | Work::Upload { .. } => (Kind::Acts, Wait::answer()),
            Work::Wait(sought) => (Kind::Waits, Wait::lasting(sought.seconds)),
            _ => (Kind::Looks, Wait::answer()),
        };
        *self.ivars().call.borrow_mut() = Some(Call {
            number,
            errand: caller.errand.clone(),
            wait,
            kind,
            pages: self.ivars().pages.get(),
            notes: self.ivars().aside.take(),
            opened: Vec::new(),
            saves: false,
            said: None,
            upload: None,
            finish,
        });
        look_later(self, number);
        if let Work::Load(url) = work {
            if !self.load(&url) {
                self.answer(number, Err(Fault::Address(url)));
            }
            return;
        }
        if let Work::Go(step) = work {
            return self.go(number, step);
        }
        let failure = self.ivars().failure.borrow().as_ref().map(Fault::from);
        if let Some(failure) = failure {
            return self.answer(number, Err(failure));
        }
        let shown = self.ivars().shown.borrow().clone();
        match shown.as_deref().map(site::place) {
            Some(Place::Blank) => self.work(number, None, work),
            Some(Place::Site(origin)) => {
                let view = Weak::from(self);
                self.ask(origin.clone(), move |allowed| {
                    let Some(view) = view.load().filter(|view| view.call() == Some(number)) else {
                        return;
                    };
                    if allowed {
                        view.work(number, Some(&origin), work);
                    } else {
                        view.answer(number, Err(Fault::Site(origin)));
                    }
                });
            }
            Some(Place::Refused) | None => self.answer(number, Err(Fault::NoPage)),
        }
    }

    /// Whether the page went on to another one since the call began, or is about to.
    pub(super) fn moved(&self) -> bool {
        let began = self.ivars().call.borrow().as_ref().map(|call| call.pages);
        began != Some(self.ivars().pages.get()) || web::state(self.web()).loading || self.ivars().asking.get() > 0
    }

    /// Looks once whether the call `number` is done.
    fn look(&self, number: u64) {
        if !self.is_open() {
            return self.answer(number, Err(Fault::Closed));
        }
        let opened = self.opened();
        let views = || opened.iter().map(|view| &**view).chain([self]);
        let seen = Seen {
            loading: views().any(|view| web::state(view.web()).loading || view.is_saving()),
            asking: views().any(|view| view.ivars().asking.get() > 0),
        };
        let turn = match self.ivars().call.borrow_mut().as_mut() {
            Some(call) => call.wait.step(seen),
            None => return,
        };
        match turn {
            Turn::Wait => look_later(self, number),
            Turn::Settled => self.answer(number, self.settled()),
            Turn::Silent => self.answer(number, Err(Fault::Silent)),
            Turn::Unanswered => self.answer(number, Err(Fault::Unanswered)),
            Turn::Slow => {
                // A page that shows can be used, however long it goes on loading more.
                let reply = if self.arrived() {
                    self.settled()
                } else {
                    web::stop(self.web());
                    Err(Fault::Slow)
                };
                self.answer(number, reply);
            }
        }
    }

    /// Whether there is a page to go on with: for a call that loads one, one that arrived since it began.
    fn arrived(&self) -> bool {
        (self.ivars().call.borrow().as_ref())
            .is_none_or(|call| call.kind != Kind::Loads || call.saves || self.ivars().pages.get() != call.pages)
    }

    /// What a call that moved the page answers, or why it did not do what it was for.
    fn settled(&self) -> Result<Reply, Fault> {
        let call = self.ivars().call.borrow();
        let said = call.as_ref().and_then(|call| call.said.clone());
        if call.as_ref().is_some_and(|call| call.upload.is_some()) {
            return Err(Fault::Page(
                "the element did not ask for files; name the file field or its button".to_string(),
            ));
        }
        drop(call);
        Ok(match said {
            Some(text) => Reply::Text(text),
            None => Reply::Page(self.page_with_notes()),
        })
    }

    fn page_with_notes(&self) -> Page {
        let mut page = self.page();
        if let Some(call) = self.ivars().call.borrow().as_ref() {
            page.notes.clone_from(&call.notes);
            if self.is_saving() {
                page.notes
                    .push("download: still running; browser_tabs lists it once it is there".to_string());
            }
        }
        page.notes.extend(self.opened().iter().map(|view| view.introduced()));
        page
    }

    /// The tabs pages opened during the call under way.
    fn opened(&self) -> Vec<Retained<AgentView>> {
        let ids = (self.ivars().call.borrow().as_ref()).map(|call| call.opened.clone());
        (ids.unwrap_or_default().into_iter())
            .filter_map(|id| self.agents().with_id(id))
            .collect()
    }

    fn with_call(&self, change: impl FnOnce(&mut Call)) {
        if let Some(call) = self.ivars().call.borrow_mut().as_mut() {
            change(call);
        }
    }

    /// Tells the agent what happened beside the page: in its console and with the answer of the call under way or the next.
    pub(super) fn note(&self, kind: &str, text: &str) {
        self.ivars().log.add(kind, text);
        let note = format!("{kind}: {}", cut(text, 500));
        let mut call = self.ivars().call.borrow_mut();
        let mut aside = self.ivars().aside.borrow_mut();
        let notes = call.as_mut().map_or(&mut *aside, |call| &mut call.notes);
        if notes.len() < NOTES {
            notes.push(note);
        }
    }

    /// The call under way waits for a download that began.
    pub(super) fn saves(&self) {
        self.with_call(|call| call.saves = true);
    }

    /// The call under way tells of the tab `id`, which a page opened.
    pub(super) fn opens(&self, id: u64) {
        self.with_call(|call| call.opened.push(id));
    }

    /// Lets the page settle after a script, whose answer, if it is the call's, is `said`.
    pub(super) fn settle(&self, said: Option<String>) {
        self.with_call(|call| {
            call.wait = Wait::settle();
            call.said = said;
        });
    }

    pub(super) fn offer(&self, files: Files) {
        self.with_call(|call| call.upload = Some(files));
    }

    /// The files the call under way has for a page that asks, once.
    pub(super) fn take_offered(&self) -> Option<Files> {
        self.ivars().call.borrow_mut().as_mut()?.upload.take()
    }

    /// Answers the call `number`, unless it has its answer.
    pub(super) fn answer(&self, number: u64, reply: Result<Reply, Fault>) {
        let call = self.ivars().call.borrow_mut().take_if(|call| call.number == number);
        if let Some(call) = call {
            (call.finish)(reply);
        }
    }

    /// Ends the call `errand` if it is the one under way. What a click already did stays done.
    pub(super) fn call_off(&self, errand: &str) {
        let call = self.ivars().call.borrow_mut().take_if(|call| call.errand == errand);
        let Some(call) = call else { return };
        if matches!(call.kind, Kind::Loads | Kind::Acts) {
            web::stop(self.web());
        }
        (call.finish)(Err(Fault::Cancelled));
    }

    /// Answers the call under way with `why`.
    pub(super) fn fails(&self, why: Fault) {
        if let Some(number) = self.call() {
            self.answer(number, Err(why));
        }
    }

    /// Answers the call under way, whichever it is, as the tab goes.
    pub(super) fn give_up(&self) {
        let call = self.ivars().call.borrow_mut().take();
        if let Some(call) = call {
            (call.finish)(Err(Fault::Closed));
        }
    }

    /// Something kept the page from moving, which answers a call that moves it.
    pub(super) fn held_back(&self, why: Fault) {
        self.refresh();
        *self.ivars().trouble.borrow_mut() = Some(why.clone());
        let number = (self.ivars().call.borrow().as_ref())
            .filter(|call| matches!(call.kind, Kind::Loads | Kind::Acts))
            .map(|call| call.number);
        if let Some(number) = number {
            self.answer(number, Err(why));
        }
    }

    /// The tab is still among those of its workspace.
    pub(super) fn is_open(&self) -> bool {
        self.tab().is_some_and(|tab| self.workspace().holds_tab(tab))
    }
}

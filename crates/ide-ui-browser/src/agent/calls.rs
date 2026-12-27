//! A call of an agent from its start to its one answer: asking whether the page's site is still allowed, running its
//! script, and waiting for the page to settle.

use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker};

use super::page::{self, Direction, Script};
use super::picture::{self, Picture};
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
    Read,
    /// A script that clicks or types.
    Act(Script),
    Scroll(Direction),
    Picture,
    Console,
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
    finish: Finish,
}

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
        self.make_room();
        let number = self.agents().next_call();
        let (kind, wait) = match work {
            Work::Load(_) => (Kind::Loads, Wait::load()),
            Work::Act(_) => (Kind::Acts, Wait::answer()),
            _ => (Kind::Looks, Wait::answer()),
        };
        *self.ivars().call.borrow_mut() = Some(Call {
            number,
            errand: caller.errand.clone(),
            wait,
            kind,
            pages: self.ivars().pages.get(),
            finish,
        });
        look_later(self, number);
        if let Work::Load(url) = work {
            if !self.load(&url) {
                self.answer(number, Err(Fault::Address(url)));
            }
            return;
        }
        let failure = self.ivars().failure.borrow().as_ref().map(Fault::from);
        if let Some(failure) = failure {
            return self.answer(number, Err(failure));
        }
        let shown = self.ivars().shown.borrow().clone();
        match shown.as_deref().map(site::place) {
            Some(Place::Blank) => self.work(number, work),
            Some(Place::Site(origin)) => {
                let view = Weak::from(self);
                self.ask(origin.clone(), move |allowed| {
                    let Some(view) = view.load().filter(|view| view.call() == Some(number)) else {
                        return;
                    };
                    if allowed {
                        view.work(number, work);
                    } else {
                        view.answer(number, Err(Fault::Site(origin)));
                    }
                });
            }
            Some(Place::Refused) | None => self.answer(number, Err(Fault::NoPage)),
        }
    }

    /// Does what the call `number` asks of a page whose site is allowed.
    fn work(&self, number: u64, work: Work) {
        match work {
            Work::Load(_) => {}
            Work::Read => self.read(number),
            Work::Act(script) => self.act(number, &script),
            Work::Scroll(direction) => {
                self.run(number, &Script::scroll(direction), |view, number, told| {
                    view.answer(number, told.map(Reply::Text));
                });
            }
            Work::Picture => {
                let view = Weak::from(self);
                picture::take(self.web(), move |taken| {
                    if let Some(view) = view.load() {
                        view.answer(number, taken.map(Reply::Picture));
                    }
                });
            }
            Work::Console => {
                let text = self.ivars().log.text();
                self.answer(number, Ok(Reply::Text(text)));
            }
        }
    }

    fn read(&self, number: u64) {
        let pages = self.ivars().pages.get();
        self.run(number, &Script::read(), move |view, number, told| {
            view.ivars().read.set(told.is_ok().then_some(pages));
            let page = view.page();
            view.answer(
                number,
                told.map(|text| Reply::Text(page::reading(&page.title, &page.url, &text))),
            );
        });
    }

    fn act(&self, number: u64, script: &Script) {
        if self.ivars().read.get() != Some(self.ivars().pages.get()) {
            return self.answer(number, Err(Fault::Stale));
        }
        self.run(number, script, |view, number, told| {
            // A click that leads to another page can take the script's answer with the page it left.
            if let Err(fault) = told
                && !view.moved()
            {
                return view.answer(number, Err(fault));
            }
            if let Some(call) = view.ivars().call.borrow_mut().as_mut() {
                call.wait = Wait::settle();
            }
        });
    }

    /// Runs `script` for the call `number`; `then` gets its answer while that call still waits.
    fn run(&self, number: u64, script: &Script, then: impl Fn(&AgentView, u64, Result<String, Fault>) + 'static) {
        let view = Weak::from(self);
        script.run(self.web(), &self.ivars().world, move |told| {
            if let Some(view) = view.load().filter(|view| view.call() == Some(number)) {
                then(&view, number, told);
            }
        });
    }

    /// Whether the page went on to another one since the call began, or is about to.
    fn moved(&self) -> bool {
        let began = self.ivars().call.borrow().as_ref().map(|call| call.pages);
        began != Some(self.ivars().pages.get()) || web::state(self.web()).loading || self.ivars().asking.get() > 0
    }

    /// Looks once whether the call `number` is done.
    fn look(&self, number: u64) {
        if !self.is_open() {
            return self.answer(number, Err(Fault::Closed));
        }
        let seen = Seen {
            loading: web::state(self.web()).loading,
            asking: self.ivars().asking.get() > 0,
        };
        let turn = match self.ivars().call.borrow_mut().as_mut() {
            Some(call) => call.wait.step(seen),
            None => return,
        };
        match turn {
            Turn::Wait => look_later(self, number),
            Turn::Settled => self.answer(number, Ok(Reply::Page(self.page()))),
            Turn::Silent => self.answer(number, Err(Fault::Silent)),
            Turn::Unanswered => self.answer(number, Err(Fault::Unanswered)),
            Turn::Slow => {
                // A page that shows can be used, however long it goes on loading more.
                let reply = if self.arrived() {
                    Ok(Reply::Page(self.page()))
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
            .is_none_or(|call| call.kind != Kind::Loads || self.ivars().pages.get() != call.pages)
    }

    /// Answers the call `number`, unless it has its answer.
    fn answer(&self, number: u64, reply: Result<Reply, Fault>) {
        let call = self.ivars().call.borrow_mut().take_if(|call| call.number == number);
        if let Some(call) = call {
            (call.finish)(reply);
        }
    }

    /// Ends the call `errand` if it is the one under way. What a click already did stays done.
    pub(super) fn call_off(&self, errand: &str) {
        let call = self.ivars().call.borrow_mut().take_if(|call| call.errand == errand);
        let Some(call) = call else { return };
        if call.kind != Kind::Looks {
            web::stop(self.web());
        }
        (call.finish)(Err(Fault::Cancelled));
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
        let number = (self.ivars().call.borrow().as_ref())
            .filter(|call| call.kind != Kind::Looks)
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

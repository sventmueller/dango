//! What an agent's call may ask of its browser. Each `done` is called exactly once.

use std::path::PathBuf;
use std::rc::Rc;

use objc2::{DefinedClass, MainThreadMarker};

use super::calls::{Files, Mocking, Reply, Sought, Step, Work};
use super::view::{AgentView, Dialog};
use super::{Agents, Caller, Click, Direction, Emulation, Fault, Mouse, Page, Picture, Shot, Storage, TABS, Who};
use super::{page, scripts, site};

/// Opens `url`, a full `http` or `https` address or `about:blank`, in the caller's tab, which is made beside the tabs of
/// its workspace where there is none, or in a new one. `done` gets the page once it loaded, at most 30 seconds later,
/// not counting the time the user is asked.
pub fn open(
    agents: &Rc<Agents>,
    mtm: MainThreadMarker,
    caller: &Caller,
    (url, in_new): (&str, bool),
    done: impl FnOnce(Result<Page, Fault>) + 'static,
) {
    let Some(address) = site::address(url) else {
        return done(Err(Fault::Address(page::cut(url, 200))));
    };
    if in_new && agents.all_of(&caller.who).len() >= TABS {
        return done(Err(Fault::Tabs));
    }
    let there = agents.of(&caller.who).filter(|_| !in_new);
    let made = || AgentView::open(agents, mtm, (&caller.who, &caller.allow), None);
    let Some(view) = there.or_else(made) else {
        return done(Err(Fault::NoWorkspace));
    };
    agents.choose(&view);
    let work = Work::Load(address.to_string());
    view.start(caller, work, Box::new(move |reply| done(reply.and_then(Reply::page))));
}

/// Takes the call `errand` of `who` back, if it still runs: it is answered with [`Fault::Cancelled`], and a page it has
/// load stops.
pub fn cancel(agents: &Agents, who: &Who, errand: &str) {
    for view in agents.all_of(who) {
        view.call_off(errand);
    }
}

/// The caller's tabs with their numbers and pages, and the files its browser keeps.
pub fn tabs(agents: &Agents, who: &Who) -> String {
    let chosen = agents.of(who).map(|view| view.number());
    let views = agents.all_of(who);
    let mut lines: Vec<String> = (views.iter())
        .map(|view| {
            let page = view.page();
            let mark = if chosen == Some(view.number()) {
                " (selected)"
            } else {
                ""
            };
            format!(
                "{}{mark}: {} {}",
                view.number(),
                page::cut(&page.title, 200),
                page::cut(&page.url, 600)
            )
        })
        .collect();
    if lines.is_empty() {
        lines.push("No tab is open.".to_string());
    }
    if let Some(files) = views
        .first()
        .map(|view| view.ivars().files.text())
        .filter(|text| !text.is_empty())
    {
        lines.push(format!(
            "\nFiles this browser keeps until its last tab closes:\n{files}"
        ));
    }
    lines.join("\n")
}

/// Has the caller's next calls use its tab `number`.
pub fn select(agents: &Agents, who: &Who, number: u64) -> Result<Page, Fault> {
    let view = numbered(agents, who, number)?;
    agents.choose(&view);
    Ok(view.page())
}

/// Closes the caller's tab `number`, or the one its calls use.
pub fn close(agents: &Agents, who: &Who, number: Option<u64>) -> Result<(), Fault> {
    let view = match number {
        Some(number) => numbered(agents, who, number)?,
        None => agents.of(who).ok_or(Fault::NoTab)?,
    };
    view.close();
    Ok(())
}

fn numbered(agents: &Agents, who: &Who, number: u64) -> Result<objc2::rc::Retained<AgentView>, Fault> {
    let found = agents.all_of(who).into_iter().find(|view| view.number() == number);
    found.ok_or_else(|| Fault::Page(format!("there is no tab {number}; list them with browser_tabs")))
}

/// The folder of the files the caller's browser keeps, and the site its tab shows.
pub fn uploads_from(agents: &Agents, who: &Who) -> Result<(PathBuf, String), Fault> {
    let view = agents.of(who).ok_or(Fault::NoTab)?;
    let shown = view.ivars().shown.borrow().clone();
    match shown.as_deref().map(site::place) {
        Some(site::Place::Site(origin)) => Ok((view.ivars().files.folder().to_path_buf(), origin)),
        _ => Err(Fault::NoPage),
    }
}

/// How the questions the page asks its user are answered from now on.
pub fn answer_dialogs(agents: &Agents, who: &Who, dialog: Dialog) -> Result<(), Fault> {
    let view = agents.of(who).ok_or(Fault::NoTab)?;
    *view.ivars().dialog.borrow_mut() = dialog;
    Ok(())
}

/// What a call does whose answer is the page the tab shows once it settled.
pub enum Action {
    Go(Step),
    Click(String, Click),
    Hover(String),
    /// Drags the first element onto the second.
    Drag(String, String),
    /// Presses a chord such as `Meta+A`, in an element or, with an empty one, where the focus is.
    Key(String, String),
    /// Replaces what the field `element` holds with `text`, or picks the option of that name, and with `submit` presses
    /// Return in it.
    Type {
        element: String,
        text: String,
        submit: bool,
    },
    /// Fills in each field with its text; a checkbox takes `true` or `false`.
    Form(Vec<(String, String)>),
    Mouse(Mouse),
    Wait(Sought),
    /// Gives `element` the files `paths`, which the user allowed for the site `origin`.
    Upload {
        element: String,
        origin: String,
        paths: Vec<PathBuf>,
    },
}

/// Does `action` in the caller's page; `done` gets the page the tab shows then.
pub fn act(agents: &Rc<Agents>, caller: &Caller, action: Action, done: impl FnOnce(Result<Page, Fault>) + 'static) {
    let work = match action {
        Action::Go(step) => Work::Go(step),
        Action::Click(element, how) => Work::Act(scripts::click(&element, &how)),
        Action::Hover(element) => Work::Act(scripts::hover(&element)),
        Action::Drag(element, onto) => Work::Act(scripts::drag(&element, &onto)),
        Action::Key(chord, element) => Work::Act(scripts::key(&chord, &element)),
        Action::Type { element, text, submit } => Work::Act(scripts::type_text(&element, &text, submit)),
        Action::Form(fields) => Work::Act(scripts::form(&fields)),
        Action::Mouse(mouse) => Work::Act(scripts::mouse(&mouse)),
        Action::Wait(sought) => Work::Wait(sought),
        Action::Upload { element, origin, paths } => Work::Upload {
            element,
            files: Files { origin, paths },
        },
    };
    start(agents, caller, work, move |reply| done(reply.and_then(Reply::page)));
}

/// What a call asks whose answer is a text.
pub enum Query {
    /// The page or the part in `element` as text: headings, links and its elements as lines such as
    /// `[e12] button "Save"`, whose ids hold until the page is read again or changes to another; with `find` only the
    /// lines that hold it.
    Read {
        element: String,
        find: String,
    },
    /// Scrolls by most of a screen and tells which part shows then.
    Scroll(Direction),
    /// The last messages, uncaught errors and unhandled rejections since the page loaded.
    Console,
    /// Runs a script in the page, or with an element beside it.
    Evaluate {
        script: String,
        element: String,
    },
    /// The requests since the page loaded whose address holds `filter`, or all of `request`.
    Traffic {
        filter: String,
        request: String,
    },
    Mocks(Mocking),
    Emulate(Emulation),
    Store(Storage),
    /// Marks an element with a text for the user, or takes the mark away without one.
    Highlight(String, String),
    Pdf,
}

/// Asks the caller's page `query`.
pub fn ask(agents: &Rc<Agents>, caller: &Caller, query: Query, done: impl FnOnce(Result<String, Fault>) + 'static) {
    let work = match query {
        Query::Read { element, find } => Work::Read(scripts::read(&element, &find)),
        Query::Scroll(direction) => Work::Tell(scripts::scroll(direction)),
        Query::Console => Work::Console,
        Query::Evaluate { script, element } => Work::Evaluate(Box::new(scripts::evaluate(&script, &element))),
        Query::Traffic { filter, request } => Work::Traffic { filter, request },
        Query::Mocks(change) => Work::Mocks(change),
        Query::Emulate(asked) => Work::Emulate(asked),
        Query::Store(asked) => Work::Store(asked),
        Query::Highlight(element, text) => Work::Tell(scripts::highlight(&element, &text)),
        Query::Pdf => Work::Pdf,
    };
    start(agents, caller, work, move |reply| done(reply.and_then(Reply::text)));
}

/// Takes a picture of `shot`, whose longest side has at most 1568 pixels; with `keeps` it also lies in full size among
/// the files of the browser.
pub fn screenshot(
    agents: &Rc<Agents>,
    caller: &Caller,
    (shot, keeps): (Shot, bool),
    done: impl FnOnce(Result<Picture, Fault>) + 'static,
) {
    let work = Work::Picture { shot, keeps };
    start(agents, caller, work, move |reply| done(reply.and_then(Reply::picture)));
}

fn start(agents: &Agents, caller: &Caller, work: Work, finish: impl FnOnce(Result<Reply, Fault>) + 'static) {
    match agents.of(&caller.who) {
        Some(view) => view.start(caller, work, Box::new(finish)),
        None => finish(Err(Fault::NoTab)),
    }
}

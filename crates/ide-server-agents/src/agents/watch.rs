//! What the server does around its sessions without a window (E291, `ide-agent-host`): it tells the user that an
//! agent finished or waits while no Mac client is there to, and it releases an idle Claude CLI nobody follows and
//! starts it again under the same id once a client turns to it.

use std::time::Instant;

use ide_agent_host::finish::{Moment, Watch, asked_by_server};
use ide_agent_host::notify::Notice;
use ide_agent_host::parking::{CHECK_AFTER, Quiet};
use ide_core::LockIgnoringPoison;
use ide_session::agents::Agent;
use ide_session::{Command, PortablePath, Reply as SessionReply, SessionId, UserRule};
use ide_thread::actor::{self, Actor};
use ide_wire::{Refusal, refusal};

use super::sessions::{Parked, Session};
use super::{Book, Job};

/// What the server follows of one session.
#[derive(Default)]
pub(super) struct Watched {
    finish: Watch,
    quiet: Quiet,
}

impl Watched {
    /// The session was released, so its quiet starts anew once it runs again.
    pub(super) fn rest(&mut self) {
        self.quiet.reset();
    }
}

/// Takes in the session's thread after a flush: a wait is told at once, a quiet is told once it held.
pub(super) fn observe(book: &mut Book, session: SessionId) {
    let (Some(driver), Some(record)) = (book.registry.get(session), book.sessions.get_mut(session)) else {
        return;
    };
    for moment in record.watched.finish.observe(driver.thread()) {
        match moment {
            Moment::Waits => tell(book, session, Notice::waits),
            Moment::Settle { epoch, after } => {
                let jobs = book.jobs.clone();
                ide_core::timer::after(after, move || {
                    jobs.send_of(session, Box::new(move |book| settled(book, session, epoch)));
                });
            }
        }
    }
}

fn settled(book: &mut Book, session: SessionId, epoch: u64) {
    let (Some(driver), Some(record)) = (book.registry.get(session), book.sessions.get_mut(session)) else {
        return;
    };
    if record.watched.finish.settled(epoch, driver.thread()) {
        let told_elsewhere = asked_by_server(driver.thread());
        *book.finishes.lock_ignoring_poison().entry(session.get()).or_default() += 1;
        if !told_elsewhere {
            tell(book, session, Notice::finished);
        }
    }
}

/// Posts the notice `make` words for the session, unless a Mac client is there whose tab tells the user itself.
fn tell(book: &Book, session: SessionId, make: fn(&str, &str, &str) -> Notice) {
    if (book.host.upgrade()).is_none_or(|host| !host.connected().with_windows().is_empty()) {
        return;
    }
    let Some(driver) = book.registry.get(session) else {
        return;
    };
    let thread = driver.thread();
    let title = match thread.title() {
        "" => driver
            .folder()
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
        title => title.to_string(),
    };
    let notice = make(
        &format!("server-session-{}", session.get()),
        &title,
        Agent::of_thread(thread.agent()).name(),
    );
    book.notifier.lock_ignoring_poison().post(&notice);
}

/// Looks at every session for whether its CLI can be released, then again after [`CHECK_AFTER`].
pub(super) fn consider_parking(book: &mut Book) {
    let (jobs, again) = (book.jobs.clone(), parking(book.generation));
    ide_core::timer::after(CHECK_AFTER, move || jobs.send(again));
    super::kept_prompts::lock(&book.kept).catch_up();
    let now = Instant::now();
    for session in book.registry.ids() {
        let releasable = releasable(book, session);
        let Some(record) = book.sessions.get_mut(session) else {
            continue;
        };
        let releasable = releasable && record.clients().is_empty();
        if record.watched.quiet.observe(releasable, now).is_some() {
            park(book, session);
        }
    }
}

/// [`consider_parking`] as a job for the book of `generation`, which a later book ignores as it runs its own.
pub(super) fn parking(generation: u64) -> Job {
    Box::new(move |book| {
        if book.generation == generation {
            consider_parking(book);
        }
    })
}

/// Whether the session's CLI rests: nothing runs, not even a process it started or the end of a checkpoint, and it has
/// an id to resume by.
fn releasable(book: &Book, session: SessionId) -> bool {
    let (Some(driver), Some(record)) = (book.registry.get(session), book.sessions.get(session)) else {
        return false;
    };
    !driver.is_ended()
        && !driver.is_working()
        && !record.is_finishing()
        && !book.jobs.is_paused(session)
        && driver.session_id().is_some()
        && driver
            .parkable()
            .is_some_and(|handle| handle.process_id().is_some() && !handle.has_process_work())
}

/// Ends the session for the client whose tab rests out of view, in the same job that finds it resting, so no prompt
/// or background work can begin in between; false when it works or another client follows it, which keeps it.
pub(super) fn release(book: &mut Book, session: SessionId) -> bool {
    if book.sessions.parked(session).is_none() {
        let clients = book.sessions.get(session).map_or(0, |record| record.clients().len());
        if clients > 1 || !releasable(book, session) {
            return false;
        }
    }
    let server = super::Caller::server(&Actor::of(actor::SERVER));
    super::end_session(book, session, &server);
    true
}

/// Ends the agent of the running `session` for now, which stays with its thread and what it offered.
pub(super) fn park(book: &mut Book, session: SessionId) {
    if !book.sessions.contains(session) {
        return;
    }
    let Some(driver) = book.registry.get_mut(session) else {
        return;
    };
    let mut parked = Parked::default();
    if let SessionReply::Offer(offer) = driver.apply(Command::Offer) {
        parked.offer = offer;
    }
    if let SessionReply::Settings(settings) = driver.apply(Command::Settings) {
        parked.settings = settings;
    }
    let (resume, thread) = (driver.session_id().map(str::to_string), driver.thread().clone());
    super::prompt_handover::released(book, session);
    book.registry.remove(session);
    if let Some(record) = book.sessions.get_mut(session) {
        record.park(resume, thread, parked);
    }
}

/// Starts a released session again under its id, as a client turns to it, with no more trust than its folder has now;
/// why it did not start, in which case it stays released with its thread, so a later turn may start it.
pub(super) fn wake(book: &mut Book, session: SessionId) -> Result<(), Refusal> {
    let Some(record) = (book.sessions.get_mut(session)).filter(|record| record.parked().is_some()) else {
        return Ok(());
    };
    if let Some(host) = book.host.upgrade()
        && let Err(why) = ide_server_tabs::place::settle(host.tabs(), &mut record.launch, record.vouched)
    {
        return Err(Refusal::coded(refusal::UNTRUSTED, why));
    }
    let started =
        super::editor_queries::launch(record.launch.clone(), &book.host, book.git).and_then(|(launch, account)| {
            book.registry.start_at(session, launch, Box::new(UserRule))?;
            Ok(account)
        });
    match started {
        Ok(account) => record.account = account,
        Err(error) => {
            ide_core::diag::report("server", format!("a released session did not start again: {error}"));
            return Err(Refusal::of(refusal::NOT_WOKEN));
        }
    }
    if matches!(record.launch.path, PortablePath::Acp(_)) {
        let launch = &record.launch;
        let (model, effort, mode) = (&launch.model, &launch.effort, &launch.choices.mode);
        let wanted = super::choice::Wanted::again(model.clone(), effort.clone(), mode.clone());
        record.wanted = Some(wanted);
    }
    record.wake();
    keep(book, session);
    let place = super::prompt_handover::place_in(book, session);
    super::prompt_handover::requeue(book, session, &place);
    Ok(())
}

/// Gives the session the server's own subscriber, which keeps it alive while no client follows it, and has its prompts
/// kept.
pub(super) fn keep(book: &mut Book, session: SessionId) {
    if let Some(SessionReply::Subscribed {
        subscriber: Some(keeper),
        ..
    }) = book
        .registry
        .get_mut(session)
        .map(|driver| driver.apply(Command::Subscribe))
        && let Some(running) = book.sessions.get_mut(session).and_then(Session::running_mut)
    {
        running.keeper = Some(keeper);
    }
    super::prompt_handover::gate(book, session);
}

#[cfg(test)]
mod tests;

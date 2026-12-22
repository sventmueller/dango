//! What the server does around its sessions without a window (E291, `ide-agent-host`): it tells the user that an
//! agent finished or waits while no Mac client is there to, and it releases an idle Claude CLI nobody follows and
//! starts it again under the same id once a client turns to it.

use std::collections::HashSet;
use std::time::Instant;

use ide_agent_host::finish::{Moment, Watch};
use ide_agent_host::notify::Notice;
use ide_agent_host::parking::{CHECK_AFTER, Quiet};
use ide_core::LockIgnoringPoison;
use ide_session::agents::Agent;
use ide_session::{Command, Offer, PortableLaunch, PortablePath, Reply as SessionReply, SessionId, UserRule};
use ide_thread::Capabilities;
use ide_thread::actor::{self, Actor};
use ide_wire::{Refusal, refusal};

use super::{Book, Job};

/// What the server follows of one session.
#[derive(Default)]
pub(super) struct Watched {
    finish: Watch,
    quiet: Quiet,
}

/// A released session: how it starts again, resuming the agent's own session with the thread it had, and what its
/// agent offered then, which the iPhone's picker shows while it sleeps (E407).
pub(super) struct Parked {
    launch: PortableLaunch,
    offer: Option<Offer>,
    settings: Option<Capabilities>,
}

impl Parked {
    /// What Claude's CLI offered when the session was released.
    pub(super) fn offer(&self) -> Option<Offer> {
        self.offer.clone()
    }

    /// The modes and settings an ACP agent reported when the session was released.
    pub(super) fn settings(&self) -> Option<Capabilities> {
        self.settings.clone()
    }

    /// The agent's id of the session, which a client coming back looks for.
    pub(super) fn session_id(&self) -> Option<String> {
        self.launch.resume.clone()
    }

    /// What its conversation was called when it was released.
    pub(super) fn title(&self) -> &str {
        self.launch.thread.as_ref().map_or("", ide_thread::Thread::title)
    }

    /// The thread it had when it was released.
    pub(super) fn thread(&self) -> Option<ide_thread::Thread> {
        self.launch.thread.clone()
    }
}

/// Takes in the session's thread after a flush: a wait is told at once, a quiet is told once it held.
pub(super) fn observe(book: &mut Book, session: SessionId) {
    let Some(driver) = book.registry.get(session) else {
        return;
    };
    let moments = book.watches.entry(session).or_default().finish.observe(driver.thread());
    for moment in moments {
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
    let (Some(driver), Some(watched)) = (book.registry.get(session), book.watches.get_mut(&session)) else {
        return;
    };
    if watched.finish.settled(epoch, driver.thread()) {
        *book.finishes.lock_ignoring_poison().entry(session.get()).or_default() += 1;
        tell(book, session, Notice::finished);
    }
}

/// Posts the notice `make` words for the session, unless a Mac client is there whose tab tells the user itself.
fn tell(book: &Book, session: SessionId, make: fn(&str, &str, &str) -> Notice) {
    if book.hub.upgrade().is_none_or(|hub| !hub.window_clients().is_empty()) {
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
    let followed: HashSet<SessionId> = (book.followers.values().flatten())
        .map(|(session, _)| *session)
        .collect();
    for session in book.registry.ids() {
        let releasable = !followed.contains(&session) && releasable(book, session);
        let quiet = book.watches.entry(session).or_default().quiet.observe(releasable, now);
        if quiet.is_some() {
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
    let Some(driver) = book.registry.get(session) else {
        return false;
    };
    !driver.is_ended()
        && !driver.is_working()
        && !book.finishing.contains_key(&session)
        && driver.session_id().is_some()
        && book.launches.contains_key(&session)
        && driver
            .parkable()
            .is_some_and(|handle| handle.process_id().is_some() && !handle.has_process_work())
}

/// Ends the session for the client whose tab rests out of view, in the same job that finds it resting, so no prompt
/// or background work can begin in between; false when it works or another client follows it, which keeps it.
pub(super) fn release(book: &mut Book, session: SessionId) -> bool {
    if !book.parked.contains_key(&session) {
        let clients = (book.followers.values())
            .filter(|held| held.iter().any(|(followed, _)| *followed == session))
            .count();
        if clients > 1 || !releasable(book, session) {
            return false;
        }
    }
    let server = super::Caller::server(&Actor::of(actor::SERVER));
    super::end_session(book, session, &server);
    true
}

pub(super) fn park(book: &mut Book, session: SessionId) {
    let (Some(mut launch), Some(driver)) = (book.launches.get(&session).cloned(), book.registry.get(session)) else {
        return;
    };
    launch.resume = driver.session_id().map(str::to_string);
    launch.session_id = None;
    launch.thread = Some(driver.thread().clone());
    if let PortablePath::Claude { rewind, .. } = &mut launch.path {
        *rewind = None;
    }
    let (mut offer, mut settings) = (None, None);
    if let Some(driver) = book.registry.get_mut(session) {
        if let SessionReply::Offer(offered) = driver.apply(Command::Offer) {
            offer = offered;
        }
        if let SessionReply::Settings(reported) = driver.apply(Command::Settings) {
            settings = reported;
        }
    }
    super::prompt_handover::released(book, session);
    book.registry.remove(session);
    book.keepers.remove(&session);
    if let Some(watched) = book.watches.get_mut(&session) {
        watched.quiet.reset();
    }
    book.parked.insert(
        session,
        Parked {
            launch,
            offer,
            settings,
        },
    );
}

/// Starts a released session again under its id, as a client turns to it, with no more trust than its folder has now;
/// why it did not start, in which case it stays released with its thread, so a later turn may start it.
pub(super) fn wake(book: &mut Book, session: SessionId) -> Result<(), Refusal> {
    let Some(mut parked) = book.parked.remove(&session) else {
        return Ok(());
    };
    if let Some(hub) = book.hub.upgrade()
        && let Err(why) = super::trust::settle(&hub, &mut parked.launch, book.vouched.contains(&session))
    {
        book.parked.insert(session, parked);
        return Err(Refusal::coded(refusal::UNTRUSTED, why));
    }
    let started = super::editor_queries::launch(parked.launch.clone(), &book.hub, &mut book.login)
        .and_then(|launch| book.registry.start_at(session, launch, Box::new(UserRule)));
    if let Err(error) = started {
        ide_core::diag::report("server", format!("a released session did not start again: {error}"));
        book.parked.insert(session, parked);
        return Err(Refusal::of(refusal::NOT_WOKEN));
    }
    if matches!(parked.launch.path, PortablePath::Acp(_)) {
        let launch = &parked.launch;
        let wanted =
            super::choice::Wanted::again(launch.model.clone(), launch.effort.clone(), launch.choices.mode.clone());
        book.choices.insert(session, wanted);
    }
    book.launches.insert(session, parked.launch);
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
    {
        book.keepers.insert(session, keeper);
    }
    super::prompt_handover::gate(book, session);
}

#[cfg(test)]
mod tests;

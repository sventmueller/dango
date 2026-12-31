//! The way between the central workspace of a paired server and what the app shows of it: the looks for what is new,
//! the user's changes, and the part that stays on the device. All of it goes over the direct connection alone. `pages`
//! asks for what shows beside the conversation.

pub(crate) mod pages;

use std::collections::HashMap;

use dispatch2::{DispatchQueue, MainThreadBound};
use ide_central::model::draft::Editing;
use ide_central::wire::{Call, Entries, Talk};
use ide_companion::deliver::Failure;
use ide_companion::{Action, Command, mac_prefix};
use objc2::MainThreadMarker;
use splat_i18n::{t, tf};

use crate::appearance::guarded;
use crate::context::{launched_with, with_context};
use crate::direct::{self, Server};
use crate::hub_model::kept::{self, Held};
use crate::hub_model::run::Run;
use crate::hub_model::{Answer, Heard, Hub, Standing, demo};
use crate::{clock, diag, later, prompts, protected, signals, worker};

/// How long the app waits before it asks all servers again, in milliseconds, though it reads the workspaces more often.
const ALL_AGAIN: f64 = 25_000.0;
/// Every how many looks at the shown server it is asked what waits there, too.
const OVERVIEW_EVERY: u32 = 5;
/// How long the time of the last answer may be off in the file, in milliseconds, so it is not written every second.
const KEPT_AGAIN: f64 = 60_000.0;
/// How long the sample hub takes to answer.
const DEMO_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// Hears on the main thread what became of a change.
type Done = Box<dyn FnOnce(MainThreadMarker, Result<(), Failure>)>;

fn with<T>(mtm: MainThreadMarker, f: impl FnOnce(&Run) -> T) -> Option<T> {
    with_context(mtm, |context| Some(f(&context.hub)))
}

/// Runs `f` with the hub, which it must not hold on to.
pub(crate) fn with_hub<T>(mtm: MainThreadMarker, f: impl FnOnce(&Hub) -> T) -> Option<T> {
    with(mtm, |run| f(&run.hub.borrow()))
}

/// Runs `f` with what the user changed of drafts and the server does not have, by their ids.
pub(crate) fn with_written<T>(mtm: MainThreadMarker, f: impl FnOnce(&mut HashMap<String, Editing>) -> T) -> Option<T> {
    with(mtm, |run| f(&mut run.written_on.borrow_mut()))
}

fn change_hub<T>(mtm: MainThreadMarker, f: impl FnOnce(&mut Hub) -> T) -> Option<T> {
    with(mtm, |run| f(&mut run.hub.borrow_mut()))
}

/// Takes up what an earlier run kept, unless this run did or already has a hub.
pub(crate) fn open(mtm: MainThreadMarker) {
    if with(mtm, |run| run.opened.get()) != Some(false) {
        return;
    }
    if launched_with("-demo") {
        with(mtm, |run| {
            run.opened.set(true);
            if !launched_with("-demo-empty") {
                *run.hub.borrow_mut() = demo::hub(clock::now(), launched_with("-stale"));
            }
        });
        return;
    }
    let Some(path) = kept::path() else { return };
    match kept::read(&path) {
        Ok(held) => {
            with(mtm, |run| {
                run.opened.set(true);
                run.written.borrow_mut().clone_from(&held);
                let mut hub = run.hub.borrow_mut();
                if hub.held().is_none() && *hub.standing() == Standing::Unknown {
                    *hub = Hub::from_kept(held);
                }
            });
        }
        Err(why) => diag::failed("opening what is kept of the central workspace", &why),
    }
}

/// Looks for what is new on all servers, unless it did a moment ago.
pub(crate) fn refresh_all(mtm: MainThreadMarker) {
    let due = with(mtm, |run| (clock::now() - run.asked_all.get()).abs() >= ALL_AGAIN);
    if due == Some(true) {
        refresh(mtm, true);
    }
}

/// Looks for what is new, on `all` servers or only that of the hub shown. A look asked for during another follows it.
pub(crate) fn refresh(mtm: MainThreadMarker, all: bool) {
    if launched_with("-demo") {
        return;
    }
    open(mtm);
    let asked = with(mtm, |run| {
        if run.looking.replace(true) {
            run.again.set(Some(all || run.again.get() == Some(true)));
            return None;
        }
        let shown = run.hub.borrow().held().map(|held| (held.prefix.clone(), held.revision));
        // Without a hub only all servers tell whether there is one.
        let all = all || shown.is_none();
        let looks = run.looks.get() + 1;
        let overview = all || looks >= OVERVIEW_EVERY;
        run.looks.set(if overview { 0 } else { looks });
        if all {
            run.asked_all.set(clock::now());
        }
        let turn = run.hub.borrow().turn();
        Some((shown, all, overview, turn))
    });
    let Some(Some((shown, all, overview, turn))) = asked else {
        return;
    };
    let since = shown.as_ref().map(|(_, revision)| *revision);
    worker::run("companion-hub", move || {
        let found = ask(shown.as_ref(), all, overview);
        DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                guarded((), || looked(mtm, found, all, (turn, since)));
            }
        });
    });
}

/// Asks the servers side by side, as a silent one takes a while to be found so; `None` where none of
/// them was reached before.
fn ask(shown: Option<&(String, u64)>, all: bool, overview: bool) -> std::io::Result<Option<Vec<Heard>>> {
    let servers = direct::saved()?;
    let paired = servers.len();
    let named: Vec<(String, Server)> = (servers.into_iter())
        .filter_map(|server| Some((server.prefix.clone()?, server)))
        .filter(|(prefix, _)| all || shown.is_some_and(|(shown, _)| shown == prefix))
        .collect();
    if named.is_empty() && paired > 0 && all {
        // Their ids are known once they first answered with their workspaces.
        return Ok(None);
    }
    let look = |(prefix, server): &(String, Server)| {
        let since = shown
            .filter(|(shown, _)| shown == prefix)
            .map(|(_, revision)| *revision);
        Heard {
            prefix: prefix.clone(),
            name: server.name.clone(),
            answer: direct::hub::look(server, ide_product::VERSION, since, overview),
        }
    };
    let look = &look;
    std::thread::scope(|scope| {
        let asked: Vec<_> = (named.iter())
            .map(|server| {
                let name = "companion-hub".to_owned();
                let spawned = std::thread::Builder::new()
                    .name(name)
                    .spawn_scoped(scope, move || look(server));
                (server, spawned.ok())
            })
            .collect();
        let answers = asked.into_iter().map(|(server, asked)| match asked {
            Some(asked) => asked.join().unwrap_or_else(|_| Heard {
                prefix: server.0.clone(),
                name: server.1.name.clone(),
                answer: Answer::Silent(t("Der Server antwortet nicht.").to_owned()),
            }),
            None => look(server),
        });
        Ok(Some(answers.collect()))
    })
}

/// Takes in what a look brought that began at `turn` of the hub, which it held up to the revision `since`.
fn looked(
    mtm: MainThreadMarker,
    found: std::io::Result<Option<Vec<Heard>>>,
    all: bool,
    (turn, since): (u64, Option<u64>),
) {
    if let (Ok(Some(found)), true) = (&found, all) {
        let paired: Vec<String> = found.iter().map(|heard| heard.prefix.clone()).collect();
        prompts::forget_said(mtm, move |prefix| !paired.iter().any(|paired| paired == prefix));
    }
    let again = with(mtm, |run| {
        run.looking.set(false);
        let mut hub = run.hub.borrow_mut();
        let before = hub.held().map(|held| held.revision);
        match found {
            Ok(Some(found)) => hub.hear(turn, found, all, since, clock::now()),
            Ok(None) => {}
            Err(why) => hub.silence(unreadable(&why)),
        }
        if hub.held().map(|held| held.revision) != before {
            run.looks.set(OVERVIEW_EVERY);
        }
        run.again.take()
    });
    changed(mtm);
    if let Some(Some(all)) = again {
        refresh(mtm, all);
    }
}

fn unreadable(why: &std::io::Error) -> String {
    tf(
        "Die gekoppelten Server lassen sich gerade nicht lesen: {}",
        &[&why.to_string()],
    )
}

/// Keeps the hub on the device as it is now and tells the screens of it.
fn changed(mtm: MainThreadMarker) {
    with(mtm, keep);
    signals::hub_changed();
}

/// Has the file say what of the hub stays, or goes where the server no longer has one.
fn keep(run: &Run) {
    if launched_with("-demo") || !run.opened.get() {
        return;
    }
    let held = run.hub.borrow().held().map(Held::to_keep);
    let mut written = run.written.borrow_mut();
    let same = match (&held, &*written) {
        (Some(held), Some(written)) => {
            let near = (held.read - written.read).abs() < KEPT_AGAIN;
            near && written.revision == held.revision && written.overview == held.overview && written.name == held.name
        }
        (None, None) => true,
        _ => false,
    };
    if same {
        return;
    }
    written.clone_from(&held);
    run.queue().exec_async(move || write(held.as_ref()));
}

fn write(held: Option<&Held>) {
    let Some(path) = kept::path() else { return };
    let done = match held {
        Some(held) => (serde_json::to_vec(held).map_err(std::io::Error::other))
            .and_then(|bytes| ide_companion::outbox::write_atomic(&path, &bytes))
            .map(|()| {
                protected::protect(&path);
                protected::leave_out_of_backups(&path);
            }),
        None => std::fs::remove_file(&path).or_else(|why| match why.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(why),
        }),
    };
    if let Err(why) = done {
        diag::failed("keeping the central workspace on the device", &why);
    }
}

/// Runs `ask` with the server of `prefix` away from the main thread, and `then` with its answer there.
fn at_server<T: Send + 'static>(
    mtm: MainThreadMarker,
    prefix: String,
    ask: impl FnOnce(&Server) -> Result<T, Failure> + Send + 'static,
    then: impl FnOnce(MainThreadMarker, Result<T, Failure>) + 'static,
) {
    let then = MainThreadBound::new(then, mtm);
    worker::run("companion-hub", move || {
        let is_it = |server: &&Server| server.prefix.as_ref() == Some(&prefix);
        let answered = match direct::saved() {
            Ok(servers) => match servers.iter().find(is_it) {
                Some(server) => ask(server),
                None => Err(Failure::Lost(
                    t("Dieses iPhone ist mit dem Server nicht gekoppelt.").to_owned(),
                )),
            },
            Err(why) => Err(Failure::Lost(unreadable(&why))),
        };
        DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let then = then.into_inner(mtm);
                guarded((), || then(mtm, answered));
            }
        });
    });
}

/// Has the server of `prefix` carry out `call` once; `done` hears of it after the hub shows what came of it.
fn change_on(mtm: MainThreadMarker, prefix: String, call: Call, done: Done) {
    let to = prefix.clone();
    let ask = move |server: &Server| direct::hub::change(server, ide_product::VERSION, &call);
    at_server(mtm, to, ask, move |mtm, answered: Result<Talk, Failure>| {
        let answered = answered.map(|talk| {
            change_hub(mtm, |hub| hub.changed(&prefix, talk));
            with(mtm, |run| run.looks.set(OVERVIEW_EVERY));
        });
        done(mtm, answered);
        changed(mtm);
        refresh(mtm, false);
    });
}

/// Why nothing goes to a server whose hub no longer shows.
pub(crate) fn elsewhere() -> Failure {
    let why = t("Die Zentrale zeigt inzwischen nicht mehr den Server, zu dem das gehört. Es wurde nichts gesendet.");
    Failure::Refused(why.to_owned())
}

/// Has the server of `prefix` carry out `call`, which is never repeated by itself, as long as its hub shows.
pub(crate) fn change(
    mtm: MainThreadMarker,
    prefix: &str,
    call: Call,
    done: impl FnOnce(MainThreadMarker, Result<(), Failure>) + 'static,
) {
    if with_hub(mtm, |hub| hub.shows(prefix)) != Some(true) {
        return done(mtm, Err(elsewhere()));
    }
    if launched_with("-demo") {
        return later::after(mtm, DEMO_DELAY, move |mtm| {
            change_hub(mtm, |hub| {
                let at = std::time::Duration::from_secs_f64(clock::now().max(0.0) / 1000.0).as_secs();
                let answered = hub.held().map(|held| demo::answer(held, &call, at));
                if let Some(talk) = answered {
                    hub.changed(demo::PREFIX, talk);
                }
            });
            done(mtm, Ok(()));
            changed(mtm);
        });
    }
    change_on(mtm, prefix.to_owned(), call, Box::new(done));
}

/// Says what the outbox holds in `command` to its server, which counts it once however often it comes.
pub(crate) fn say(mtm: MainThreadMarker, command: Command, done: Done) {
    let Action::Say { server, text } = command.action else {
        return;
    };
    let call = Call::Say {
        once: command.id,
        text,
        project: None,
        spoken: false,
        files: Vec::new(),
    };
    change_on(mtm, mac_prefix(&server).to_owned(), call, done);
}

/// Fetches what was said before the first entry held; `done` hears whether that brought more.
pub(crate) fn earlier(mtm: MainThreadMarker, done: impl FnOnce(MainThreadMarker, Result<(), Failure>) + 'static) {
    let first = with_hub(mtm, |hub| {
        let held = hub.held()?;
        Some((held.prefix.clone(), held.entries.first()?.id))
    });
    let Some(Some((prefix, before))) = first else {
        return done(mtm, Ok(()));
    };
    let call = Call::EarlierTalk { before };
    let ask = move |server: &Server| direct::hub::read(server, ide_product::VERSION, &call);
    at_server(mtm, prefix.clone(), ask, move |mtm, found: Result<Entries, Failure>| {
        let found = found.map(|found| {
            change_hub(mtm, |hub| hub.earlier(&prefix, before, found));
        });
        done(mtm, found);
        signals::hub_changed();
    });
}

/// Shows the hub of the server `prefix` instead.
pub(crate) fn choose(mtm: MainThreadMarker, prefix: &str) {
    change_hub(mtm, |hub| hub.choose(prefix));
    signals::hub_changed();
    refresh(mtm, true);
}

/// The user writes to the hub shown, which then stays although they wanted another before.
pub(crate) fn stay(mtm: MainThreadMarker) {
    change_hub(mtm, Hub::stay);
}

/// Drops at once what the app holds and keeps of the server of `prefix`, with which this iPhone is no longer paired.
pub(crate) fn forget(mtm: MainThreadMarker, prefix: &str) {
    if launched_with("-demo") {
        return;
    }
    open(mtm);
    change_hub(mtm, |hub| hub.forget(prefix));
    let gone = prefix.to_owned();
    prompts::forget_said(mtm, move |prefix| prefix == gone);
    with(mtm, |run| {
        // A file that could not be read may be that server's, and any server has all of its own.
        if !run.opened.replace(true) {
            run.queue().exec_async(|| write(None));
        }
    });
    changed(mtm);
    refresh(mtm, true);
}

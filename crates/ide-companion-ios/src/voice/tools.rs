//! Carries out the functions the model calls (E245) as `speech::tools` plans them: reads go to the Macs' records or to
//! the Mac itself, everything that acts on a Mac is sent as a `Command` as a tap would (E241).

use dispatch2::DispatchQueue;
use ide_cloud::Cloud;
use ide_companion::{Action, Want};
use objc2::MainThreadMarker;

use crate::context::with_cloud;
use crate::digest::digest;
use crate::speech::orders;
use crate::speech::realtime::Call;
use crate::speech::tools::{NO_ICLOUD, Outcome, RequestAnswer, Task, configure, listing, plan, receipted, sent};
use crate::{fresh_thread, link, remote};

/// Carries out `call`; `done` runs on some thread.
pub(crate) fn run(mtm: MainThreadMarker, call: &Call, done: impl FnOnce(Outcome) + Send + 'static) {
    match plan(call) {
        Task::Done(outcome) => done(outcome),
        Task::List => cloud(mtm, done, |cloud, done| {
            link::snapshots(cloud, move |found| done(Outcome::result(listing(found))));
        }),
        Task::Overview => cloud(mtm, done, |cloud, done| {
            link::snapshots(cloud, move |found| done(Outcome::result(orders::overview(found))));
        }),
        Task::Read { session, page } => cloud(mtm, done, move |cloud, done| {
            fresh_thread::read(mtm, cloud, session, move |view| {
                done(Outcome::result(digest(view, page)))
            });
        }),
        Task::Act(action) => act(mtm, action, done),
        Task::Answer(asked) => answer(mtm, asked, done),
        Task::Configure { session, wanted } => cloud(mtm, done, move |cloud, done| {
            fresh_thread::read(mtm, cloud, session.clone(), move |view| {
                match configure(view, session, &wanted) {
                    Ok(actions) => on_main(move |mtm| send_all(mtm, actions, done)),
                    Err(refused) => done(refused),
                }
            });
        }),
        Task::ReadOrder { session } => remote::fetch(mtm, Want::Order { session }, false, move |_, found| {
            done(orders::read_order(found));
        }),
        Task::AnswerOrder(asked) => {
            let want = Want::Order {
                session: asked.session.clone(),
            };
            remote::fetch(mtm, want, false, move |mtm, found| match asked.action(found) {
                Ok(action) => act(mtm, action, done),
                Err(refused) => done(refused),
            });
        }
        Task::ReadCi { workspace } => remote::fetch(mtm, Want::Ci { workspace }, false, move |_, found| {
            done(orders::read_ci(found));
        }),
    }
}

/// Runs `f` with iCloud and `done`, or tells `done` that there is none.
fn cloud<D: FnOnce(Outcome)>(mtm: MainThreadMarker, done: D, f: impl FnOnce(&Cloud, D)) {
    let mut waiting = Some((done, f));
    with_cloud(mtm, |cloud| {
        if let Some((done, f)) = waiting.take() {
            f(cloud, done);
        }
    });
    if let Some((done, _)) = waiting {
        done(Outcome::refused(NO_ICLOUD));
    }
}

fn on_main(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            f(mtm);
        }
    });
}

/// Sends `action` to its Mac without waiting for what becomes of it.
fn act(mtm: MainThreadMarker, action: Action, done: impl FnOnce(Outcome) + Send + 'static) {
    cloud(mtm, done, move |cloud, done| {
        let opens = matches!(action, Action::NewThread { .. });
        let command = link::command(action);
        if opens {
            crate::diag::note(&command.id, "new-thread");
        }
        link::dispatch(cloud, crate::context::sender(mtm), command, Vec::new(), move |stored| {
            done(sent(stored));
        });
    });
}

/// Answers a request once the thread as it is now still has it, and waits for the Mac's receipt as a card's answer
/// does (E283).
fn answer(mtm: MainThreadMarker, asked: RequestAnswer, done: impl FnOnce(Outcome) + Send + 'static) {
    cloud(mtm, done, move |cloud, done| {
        link::thread(cloud, &asked.session.clone(), move |view| match asked.action(view) {
            Ok(action) => on_main(move |mtm| {
                remote::act(mtm, action, false, move |_, receipt| done(receipted(receipt)));
            }),
            Err(refused) => done(refused),
        });
    });
}

/// Sends `actions` one after another, stopping at the first that fails; the outcome is the last one's.
fn send_all(mtm: MainThreadMarker, mut actions: Vec<Action>, done: impl FnOnce(Outcome) + Send + 'static) {
    let first = actions.remove(0);
    if actions.is_empty() {
        return act(mtm, first, done);
    }
    let done: Box<dyn FnOnce(Outcome) + Send> = Box::new(done);
    act(mtm, first, move |outcome| {
        if outcome.command.is_none() {
            return done(outcome);
        }
        on_main(move |mtm| send_all(mtm, actions, done));
    });
}

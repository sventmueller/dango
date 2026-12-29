//! What the agents' thread does with a command on a session, once the disk has the prompt it carries.

use ide_session::{Command, HandleReply, Reply as SessionReply, SessionId};
use ide_thread::actor::Actor;

use super::queue::Pending;
use super::{
    Book, asking, calls, flush, kept_prompts, on_this_machine, prompt_handover, run_on_handle, sessions, watch,
};

/// A command on a session, with the key its prompt is kept under.
pub(super) struct Called {
    /// The client and the session.
    pub(super) asked: (u64, SessionId),
    pub(super) actor: Actor,
    pub(super) command: Command,
    pub(super) key: Option<prompt_handover::Keyed>,
}

/// Runs the command of `call`, of whose prompt `written` is on the disk already.
pub(super) fn carry_out(
    book: &mut Book,
    call: Called,
    written: Option<kept_prompts::Ahead>,
    answer: Pending<SessionReply>,
) {
    let Called {
        asked,
        actor,
        command,
        key,
    } = call;
    let (_, session) = asked;
    let feeds = calls::FeedCall::of(&command);
    if feeds.is_stale(book, asked) {
        return answer.send(SessionReply::Done);
    }
    // Reading the thread, as the iPhone bridge does every round, leaves a released session asleep.
    if let Some(reply) = book.sessions.get(session).and_then(|record| asleep(record, &command)) {
        return answer.send(reply);
    }
    if let Err(why) = watch::wake(book, session) {
        return answer.refuse(why);
    }
    let there = (book.sessions.get(session)).and_then(|record| record.launch.there.clone());
    let mut command = match (command, there) {
        (Command::Send(prompt), Some(there)) => Command::Send(on_this_machine(prompt, there)),
        (Command::Join(prompt), Some(there)) => Command::Join(on_this_machine(prompt, there)),
        (command, _) => command,
    };
    if let Some(reply) = prompt_handover::came_back(book, asked, &command) {
        return answer.send(reply);
    }
    let own = (book.registry.get_mut(session))
        .and_then(|driver| asking::answered((session, driver), &mut book.hearers, &command, &actor));
    if let Some(reply) = own {
        flush(book, session);
        return answer.send(reply);
    }
    if matches!(command, Command::StopTurn)
        && let Some(driver) = book.registry.get_mut(session)
    {
        asking::stopped((session, driver), &mut book.hearers);
    }
    calls::only_held(book, asked, &mut command);
    let sent = key.map(|key| prompt_handover::before(book, asked, (key, written), &mut command));
    let sent = match sent.transpose() {
        Ok(sent) => sent,
        Err(why) => return answer.refuse(why),
    };
    let reply = match book.registry.get_mut(session) {
        Some(driver) => match command.on_handle(Some(driver.kind())) {
            Some(call) => return run_on_handle(driver, call, answer, HandleReply::applied),
            None => Some(driver.apply_by(command, &actor)),
        },
        None => None,
    };
    let reply = match sent {
        Some(sent) => match prompt_handover::keep(book, session, &sent, reply) {
            Ok(reply) => reply,
            Err(why) => return answer.refuse(why),
        },
        None => reply,
    };
    let Some(reply) = reply else {
        return answer.refuse(calls::gone());
    };
    feeds.answered(book, asked, &reply);
    answer.send(reply);
}

/// What a released session answers `command` with from what it had, as reading it must not start it again.
fn asleep(record: &sessions::Session, command: &Command) -> Option<SessionReply> {
    let parked = record.parked()?;
    match command {
        Command::Thread => {
            let thread = record.launch.thread.clone()?;
            Some(SessionReply::Thread(Box::new(thread)))
        }
        Command::Offer => Some(SessionReply::Offer(parked.offer.clone())),
        Command::Settings => Some(SessionReply::Settings(parked.settings.clone())),
        _ => None,
    }
}

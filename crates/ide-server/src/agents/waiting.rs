//! How the agents' thread keeps the prompts it answered for until their agent takes them (C1, `kept`): a prompt sent
//! under a call's key that still waits after the driver took it is on the disk before its answer leaves, or taken
//! back; after a restart the server starts each kept tab with waiting prompts again and they go out in their order.

use std::sync::Weak;

use ide_core::LockRepairing;

use ide_session::{Command, Delivery, PortableLaunch, Prompt, Reply as SessionReply, SessionId};

use super::kept::{self, Place};
use super::once::Prompted;
use super::queue::Kind;
use super::{Agents, Answer, Book};
use crate::hub::Hub;

/// The key a prompt is kept under: the client's id of the call, and the key of the call in the table of the calls
/// sent once, where it is one of those.
#[derive(Debug, Clone)]
pub(crate) struct Keyed {
    pub(crate) key: String,
    pub(crate) once: Option<String>,
}

/// A prompt about to go to a session under its key.
pub(super) struct Before {
    keyed: Keyed,
    prompt: Prompt,
}

impl Agents {
    /// Keeps the prompts that wait for their agent in `dir` from now on, and lets those an earlier run kept go out
    /// once their tabs started again.
    pub(crate) fn keep_prompts_in(&self, dir: std::path::PathBuf) {
        let places = {
            let mut kept = super::kept::lock(&self.kept);
            kept.keep_in(dir);
            kept.places()
        };
        if places.is_empty() {
            return;
        }
        let hub = self.hub.clone();
        let spawned = std::thread::Builder::new()
            .name("server-prompts-resume".into())
            .spawn(move || resume(&hub, places));
        match spawned {
            Ok(thread) => *self.resuming.lock_repairing("the resume of waiting prompts", |_| {}) = Some(thread),
            Err(error) => ide_core::diag::report("server", format!("no thread to send the waiting prompts: {error}")),
        }
    }

    /// Waits until the tabs whose prompts waited over a restart started.
    #[cfg(test)]
    pub(crate) fn resumed(&self) {
        let thread = self
            .resuming
            .lock_repairing("the resume of waiting prompts", |_| {})
            .take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    /// Sends `prompt` to session `id` under the iPhone's command `key`, into the turn that runs where its agent takes
    /// it there, else kept until its agent takes it.
    pub(crate) fn send_keyed(&self, id: u64, prompt: Prompt, key: &str, answer: Answer) {
        let bytes = prompt.message.text.len();
        let keyed = Keyed {
            key: key.to_owned(),
            once: None,
        };
        self.run_command(
            crate::cloud::state::CLIENT,
            id,
            bytes,
            (Command::Join(prompt), Some(keyed)),
            answer,
        );
    }

    /// Whether the prompt of call `key` waits for its agent, here or for its conversation to start again.
    pub(crate) fn holds_prompt(&self, key: &str) -> bool {
        super::kept::lock(&self.kept).holds(key)
    }

    /// The session the prompt of call `key` waits in now.
    #[cfg(test)]
    pub(crate) fn prompt_queued_in(&self, key: &str) -> Option<u64> {
        kept::lock(&self.kept).queued_in(key)
    }

    /// Sends the prompts that wait for `place` into session `session`, which runs it now.
    pub(crate) fn requeue(&self, session: u64, place: Place) {
        self.post(super::queue::Queued::plain(
            Kind::Internal,
            Box::new(move |book| requeue(book, SessionId::new(session), &place)),
        ));
    }
}

/// Starts each kept tab whose prompts wait and sends them; a place without a tab waits for a client to start its
/// conversation.
fn resume(hub: &Weak<Hub>, places: Vec<Place>) {
    for place in places {
        let Some(hub) = hub.upgrade() else {
            return;
        };
        let Some(tab) = tab_of(&hub, &place) else {
            continue;
        };
        match crate::tabs::serve::start(&hub, &tab, None) {
            Ok(opened) => {
                if let Some(session) = opened.session {
                    hub.agents().requeue(session, place);
                }
            }
            Err(why) => ide_core::diag::report(
                "server",
                format!("a tab with waiting prompts did not start: {}", why.reason()),
            ),
        }
    }
}

/// The kept tab prompts for `place` go to.
fn tab_of(hub: &Hub, place: &Place) -> Option<String> {
    let kept = hub.tabs().kept();
    let mut tabs = kept.workspaces.iter().flat_map(|workspace| workspace.tabs.iter());
    tabs.find(|tab| {
        !tab.id.is_empty()
            && (place.tab.as_deref() == Some(tab.id.as_str())
                || place
                    .conversation
                    .as_deref()
                    .is_some_and(|c| tab.conversation() == Some(c)))
    })
    .map(|tab| tab.id.clone())
}

/// Where a session started from `launch` goes: the conversation it resumes or begins.
pub(super) fn place_of(launch: &PortableLaunch) -> Place {
    Place {
        conversation: launch.resume.clone().or_else(|| launch.session_id.clone()),
        tab: None,
    }
}

/// Sends the prompts that wait for `place` into `session`.
pub(super) fn requeue(book: &mut Book, session: SessionId, place: &Place) {
    if place.conversation.is_none() && place.tab.is_none() {
        return;
    }
    let due = super::kept::lock(&book.kept).due(place);
    for (key, prompt) in due {
        let Some(driver) = book.registry.get_mut(session) else {
            return;
        };
        match driver.send(prompt) {
            Ok(turn) => super::kept::lock(&book.kept).queued(&key, session.get(), turn),
            Err(error) => {
                ide_core::diag::report("server", format!("a waiting prompt did not go yet: {error}"));
                return;
            }
        }
    }
}

/// Notes prompt `prompt` of `keyed` before it goes to `session`: how many user lines had its print, so a restart
/// tells whether it arrived (F2).
pub(super) fn before(book: &Book, session: SessionId, keyed: Keyed, prompt: &Prompt) -> Before {
    if let (Some(once), Some(driver), Some(hub)) = (&keyed.once, book.registry.get(session), book.hub.upgrade()) {
        let print = kept::print(&prompt.message);
        let before = kept::count_prints(driver.thread(), &print);
        hub.agents().once.note_prompt(once, Prompted { print, before });
    }
    Before {
        keyed,
        prompt: prompt.clone(),
    }
}

/// Keeps the prompt `before` tells of where `reply` says it waits in `session`; one the server cannot keep is taken
/// back and refused as not run, with why.
pub(super) fn keep(
    book: &mut Book,
    session: SessionId,
    before: Before,
    reply: Option<SessionReply>,
) -> Result<Option<SessionReply>, &'static str> {
    let Some(driver) = book.registry.get_mut(session) else {
        return Ok(reply);
    };
    let turn = match &reply {
        Some(SessionReply::Sent(Ok(turn))) => Some(*turn),
        Some(SessionReply::Steered(Ok(_))) => driver.steered(),
        _ => None,
    };
    let Some(turn) = turn else {
        return Ok(reply);
    };
    if driver.delivery(turn) != Delivery::Waiting {
        return Ok(reply);
    }
    let conversation = (book.launches.get(&session))
        .and_then(|launch| launch.resume.clone().or_else(|| launch.session_id.clone()))
        .or_else(|| driver.session_id().map(str::to_owned));
    let tab = book.hub.upgrade().and_then(|hub| {
        let kept = hub.tabs().kept();
        let mut tabs = kept.workspaces.iter().flat_map(|workspace| workspace.tabs.iter());
        tabs.find(|tab| !tab.id.is_empty() && tab.session == Some(session.get()))
            .map(|tab| tab.id.clone())
    });
    let place = Place { conversation, tab };
    let added = super::kept::lock(&book.kept).add(&before.keyed.key, place, &before.prompt, (session.get(), turn));
    match added {
        Ok(()) => Ok(reply),
        Err(why) => match driver.withdraw(turn) {
            Some(_) => Err(why),
            // It left the queue already: for its checkpoint, or into the running turn.
            None => Ok(reply),
        },
    }
}

/// Lets go of the prompts of `session` its agent took.
pub(super) fn heard(book: &mut Book, session: SessionId) {
    let Some(driver) = book.registry.get(session) else {
        return;
    };
    super::kept::lock(&book.kept).heard(session.get(), |turn| driver.delivery(turn));
}

#[cfg(test)]
mod tests;

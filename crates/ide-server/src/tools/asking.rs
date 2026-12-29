//! The question whether an agent may do something: a card in its thread, which waits however long until a Mac or the
//! iPhone answers it, or a sheet in a client for an agent without a thread of the server's.

use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use ide_agent_core::language::Cancellation;
use ide_agent_host::notify::Notice;
use ide_mcp::link::Reason;
use ide_mcp::wire::{ANSWERING, Ask, Errand, Verdict};
use ide_thread::ThreadId;
use splat_i18n::tf;

use super::calls::{Project, Who};
use super::errand;
use super::words::Words;
use crate::agents;
use crate::hub::Hub;

const REFUSED: &str = "The user did not allow this. Do not try to reach the same in another way.";
pub(super) const CANCELLED: &str = "Cancelled.";

/// How often a waiting call looks whether its agent still wants it.
const LOOK: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Agreed {
    Once,
    Always,
}

/// Why something is not done, as the agent reads it.
pub(super) enum Denied {
    ByUser(Reason),
    Otherwise(Reason),
}

impl From<Reason> for Denied {
    fn from(why: Reason) -> Denied {
        Denied::Otherwise(why)
    }
}

impl From<Denied> for Reason {
    fn from(denied: Denied) -> Reason {
        match denied {
            Denied::ByUser(why) | Denied::Otherwise(why) => why,
        }
    }
}

/// Has the user agree with `words` before `tool` runs for `who`; the error is why it does not.
pub(super) fn ask(
    hub: &Hub,
    (who, project): (&Who, &Project),
    tool: &'static str,
    words: Words,
    cancel: &Cancellation,
) -> Result<Agreed, Reason> {
    put(hub, (who, project), (tool, false), words, cancel).map_err(Reason::from)
}

/// As [`ask`], but only the user's own app or a paired device can agree.
pub(super) fn ask_app(
    hub: &Hub,
    asks: (&Who, &Project),
    tool: &'static str,
    words: Words,
    cancel: &Cancellation,
) -> Result<Agreed, Denied> {
    put(hub, asks, (tool, true), words, cancel)
}

fn put(
    hub: &Hub,
    (who, project): (&Who, &Project),
    (tool, guarded): (&'static str, bool),
    words: Words,
    cancel: &Cancellation,
) -> Result<Agreed, Denied> {
    let agreed = match who.session {
        Some(session) => in_thread(hub, session, (tool, guarded), words, cancel),
        None => in_client(hub, project, (words, guarded), cancel),
    }?;
    if cancel.is_cancelled() {
        return Err(Reason::from(CANCELLED).into());
    }
    Ok(agreed)
}

fn in_thread(
    hub: &Hub,
    session: u64,
    (tool, guarded): (&'static str, bool),
    words: Words,
    cancel: &Cancellation,
) -> Result<Agreed, Denied> {
    let question = agents::Question {
        tool,
        title: words.title,
        detail: Some(words.detail).filter(|detail| !detail.is_empty()),
        command: words.command,
        always: words.always,
        guarded,
    };
    let waiting = hub.agents().ask_user(session, question);
    loop {
        match waiting.answer.recv_timeout(LOOK) {
            Ok(agents::Verdict::Once) => return Ok(Agreed::Once),
            Ok(agents::Verdict::Always) => return Ok(Agreed::Always),
            Ok(agents::Verdict::Refused(None)) => return Err(Denied::ByUser(REFUSED.into())),
            Ok(agents::Verdict::Refused(Some(why))) => {
                return Err(Denied::ByUser(format!("{REFUSED} The user says: {why}").into()));
            }
            Err(RecvTimeoutError::Disconnected) => {
                let why = "The user stopped you or your session ended, so this was not done.";
                return Err(Reason::from(why).into());
            }
            Err(RecvTimeoutError::Timeout) if cancel.is_cancelled() => {
                hub.agents().withdraw(&waiting);
                return Err(Reason::from(CANCELLED).into());
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn in_client(
    hub: &Hub,
    project: &Project,
    (words, guarded): (Words, bool),
    cancel: &Cancellation,
) -> Result<Agreed, Denied> {
    let detail = [Some(words.detail), words.command].into_iter().flatten();
    let asked = Ask {
        id: ThreadId::new().to_string(),
        project: project.folder.clone(),
        title: words.title,
        detail: detail.filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n\n"),
        always: words.always.is_some(),
    };
    let app = if guarded {
        errand::own_app(hub, project)
    } else {
        errand::app(hub, project)
    };
    let Some(app) = app else {
        hub.agents().post_notice(&Notice {
            key: format!("tools {}", asked.id),
            title: asked.title,
            body: tf("Öffne {}, damit der Agent dich fragen kann.", &[ide_product::NAME]),
        });
        return Err(Reason::from(format!(
            "The user has to allow this in {}, which is not open now. Ask them to open it, then try again.",
            ide_product::NAME
        ))
        .into());
    };
    let id = asked.id.clone();
    match errand::send(&*app, &Errand::Ask(asked), &id, ANSWERING, cancel)? {
        Verdict::Once => Ok(Agreed::Once),
        Verdict::Always => Ok(Agreed::Always),
        Verdict::No => Err(Denied::ByUser(REFUSED.into())),
    }
}

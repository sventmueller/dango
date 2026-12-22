//! The calls a client makes under an id of its own, which the server runs once (E424, E428), typed, with those about the
//! server's agent sessions beside them: a sign of life (E434) and the one list of the sessions (E430).

use std::collections::HashSet;
use std::time::Duration;

use ide_core::LockRepairing;
use ide_session::manage::ActCall;
use ide_session::{Command, HandleCall, HandleReply, LaunchError, PortableLaunch, Reply as SessionReply};
use ide_wire::{
    Call, Content, Earlier, NewTab, OpenedTerminal, Opening, Refusal, Reply, SessionList, TerminalSpec, refusal,
    stored_reply,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{AskError, Client};

/// What became of a call to a session or under an id of the client.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionOutcome<T> {
    Answered(T),
    /// The server runs no such session, or the add-on did not take the call.
    Absent,
    /// The call of that id still runs; asking again under the same id gets its answer.
    Running,
    /// The call may or may not have taken effect, as the server stopped while it ran; it is not run again.
    Unclear(String),
    /// The call did not run, with the server's reason.
    Refused(String),
    /// The call did not run, as the server lets no program run in the folder, with its words.
    Untrusted(String),
    /// The call did not run now, for this reason that passes; it may come again under the same id (E473).
    Busy(String),
    /// No answer came in time, or the connection ended after the call went out; asking again under the same id gets
    /// its answer without running it twice.
    Unanswered,
    /// The connection was closed before the call went out: the server is not reachable now.
    NotSent,
    /// The server does not take the call, as [`AskError::Unsupported`] tells.
    Unsupported(Refusal),
    /// The answer could not be read here.
    Unreadable(String),
}

impl<T> SessionOutcome<T> {
    /// Whether asking again under the same id may tell more.
    pub fn is_open(&self) -> bool {
        matches!(
            self,
            SessionOutcome::Running | SessionOutcome::Unanswered | SessionOutcome::Busy(_)
        )
    }
}

/// A call of this size asks first whether the server knows its id, as it may have gone out over an earlier connection:
/// the question costs one round trip, the call again minutes on a slow network.
const LARGE: usize = 64 * 1024;

/// How many bytes the payload of `call` has.
fn size(call: &Call) -> usize {
    match call {
        Call::StartSession { launch: payload, .. }
        | Call::Session { command: payload, .. }
        | Call::SessionHandle { call: payload, .. }
        | Call::Addon { call: payload, .. }
        | Call::StartTab {
            launch: Some(payload), ..
        } => payload.text().len(),
        Call::OpenTab(NewTab {
            opening: Opening::Agent {
                launch: Some(payload), ..
            },
            ..
        }) => payload.text().len(),
        _ => 0,
    }
}

impl Client {
    /// Sends `call`; one under a client's id that went out before, or is large, is asked after first and only sent where
    /// the server does not know its id (E469).
    pub(super) fn under_id(&self, call: Call, wait: Duration) -> Result<Reply, AskError> {
        let Some(earlier) = call.earlier() else {
            return self.ask(call, wait);
        };
        let went_out = self.went_out().contains(&earlier);
        if went_out || size(&call) >= LARGE {
            let asked = self.ask_after(&call, earlier.clone(), wait);
            match asked {
                Err(AskError::Refused(why)) if why.is(refusal::UNHEARD) => {}
                // The call itself went out before, so it is as unsettled as it was.
                Err(AskError::NotSent) if went_out => return Err(AskError::Expired),
                asked => return self.noted(earlier, asked),
            }
        }
        let asked = self.ask(call, wait);
        self.noted(earlier, asked)
    }

    /// `asked`, after noting whether the call `earlier` still has an end to be asked after. One that did not leave this
    /// connection while it lasts may be asked again, as one without an answer.
    fn noted(&self, earlier: Earlier, asked: Result<Reply, AskError>) -> Result<Reply, AskError> {
        let mut went_out = self.went_out();
        let open = match &asked {
            Err(AskError::Expired | AskError::Closed) => true,
            Err(AskError::Refused(why)) => why.is(refusal::RUNNING),
            _ => false,
        };
        if open {
            went_out.insert(earlier);
        } else {
            went_out.remove(&earlier);
        }
        drop(went_out);
        match asked {
            Err(AskError::NotSent) if self.is_open() => Err(AskError::Expired),
            asked => asked,
        }
    }

    fn went_out(&self) -> std::sync::MutexGuard<'_, HashSet<Earlier>> {
        self.went_out.lock_or_reset("the calls that went out")
    }

    /// Asks the server for a sign of life and gives its instance, which changes with every start.
    pub fn ping(&self, wait: Duration) -> Result<String, AskError> {
        match self.ask(Call::Ping, wait)? {
            Reply::Pong { instance } => Ok(instance),
            other => Err(unexpected(&other)),
        }
    }

    /// Opens the terminal `spec` describes under the client's id `once`, made before the first try: asking again with it
    /// opens no second terminal.
    pub fn open_terminal(&self, once: &str, spec: TerminalSpec, wait: Duration) -> SessionOutcome<OpenedTerminal> {
        let once = once.to_owned();
        match self.under_id(Call::OpenTerminal { spec, once }, wait) {
            Ok(Reply::Terminal(opened)) => SessionOutcome::Answered(opened),
            asked => outcome_of(asked),
        }
    }

    /// [`Client::addon`] for a `call` that carries `once`, the client's id of it made before the first try.
    pub fn addon_once(&self, addon: &str, call: &impl Serialize, wait: Duration) -> SessionOutcome<Content> {
        match Call::addon(addon, call) {
            Ok(call) => outcome(self.under_id(call, wait)),
            Err(error) => SessionOutcome::Refused(error.to_string()),
        }
    }

    /// Every session the server runs, with its agent's id.
    pub fn session_list(&self, wait: Duration) -> Result<SessionList, AskError> {
        match self.ask(Call::SessionList, wait)? {
            Reply::SessionList(list) => Ok(list),
            other => Err(unexpected(&other)),
        }
    }

    /// Starts `launch` under the client's `key`, made before the first try: asking again with the same key starts no
    /// second session (E428). Gives the server's number of the session or why it did not start.
    pub fn start_once(
        &self,
        key: &str,
        launch: &PortableLaunch,
        wait: Duration,
    ) -> SessionOutcome<Result<u64, LaunchError>> {
        let launch = match Content::of(launch) {
            Ok(launch) => launch,
            Err(error) => return SessionOutcome::Refused(error.to_string()),
        };
        let once = key.to_owned();
        match self.under_id(Call::StartSession { launch, once }, wait) {
            Ok(Reply::Started { session }) => SessionOutcome::Answered(Ok(session)),
            Err(AskError::Refused(why)) if let Some(error) = launch_error(&why) => SessionOutcome::Answered(Err(error)),
            asked => outcome_of(asked),
        }
    }

    /// Runs `command` on session `id` under the client's id `once`, made before the first try (E424).
    pub fn command_once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> SessionOutcome<SessionReply> {
        let command = match Content::of(command) {
            Ok(content) if !command.reads() => content,
            // The server keeps no id of a command that only reads, so it answers each one anew.
            Ok(command) => {
                return outcome(self.ask(
                    Call::Session {
                        id,
                        command,
                        once: None,
                    },
                    wait,
                ));
            }
            Err(error) => return SessionOutcome::Refused(error.to_string()),
        };
        let once = Some(once.to_owned());
        outcome(self.under_id(Call::Session { id, command, once }, wait))
    }

    /// Runs `call` on the handle of session `id` under the client's id `once`, as [`Client::command_once`]; a rename
    /// without a revision carries that of the list as it is now.
    pub fn handle_once(&self, id: u64, once: &str, call: &HandleCall, wait: Duration) -> SessionOutcome<HandleReply> {
        let named;
        let call = match call {
            HandleCall::Act(ActCall::Rename { title, revision: 0 }) => {
                let revision = match self.session_list(wait) {
                    Ok(list) => list.revision,
                    Err(why) => return outcome_of(Err(why)),
                };
                let title = title.clone();
                named = HandleCall::Act(ActCall::Rename { title, revision });
                &named
            }
            call => call,
        };
        let call = match Content::of(call) {
            Ok(content) if !call.reads() => content,
            Ok(call) => return outcome(self.ask(Call::SessionHandle { id, call, once: None }, wait)),
            Err(error) => return SessionOutcome::Refused(error.to_string()),
        };
        let once = Some(once.to_owned());
        outcome(self.under_id(Call::SessionHandle { id, call, once }, wait))
    }
}

/// Why the agent did not start, where `refusal` is that of a start that failed.
fn launch_error(refusal: &Refusal) -> Option<LaunchError> {
    refusal
        .is(refusal::NOT_STARTED)
        .then(|| (refusal.detail(stored_reply::WHY)).unwrap_or_else(|| LaunchError::Start(refusal.reason.clone())))
}

pub(super) fn unexpected(reply: &Reply) -> AskError {
    AskError::Unreadable(format!("an answer the call does not take: {reply:?}"))
}

/// What the server's answer `asked` to a session call says.
pub(crate) fn outcome<T: DeserializeOwned>(asked: Result<Reply, AskError>) -> SessionOutcome<T> {
    match asked {
        Ok(Reply::Answer(answer)) => {
            // The answer `null` comes back from the server's disk as none.
            let text = answer.as_ref().map_or("null", Content::text);
            match serde_json::from_str(text) {
                Ok(answer) => SessionOutcome::Answered(answer),
                Err(error) => SessionOutcome::Unreadable(error.to_string()),
            }
        }
        asked => outcome_of(asked),
    }
}

/// What an answer to a call under a client's id says beyond the answer itself: that it runs, ended unclear, was
/// refused or got no answer.
pub(crate) fn outcome_of<T>(asked: Result<Reply, AskError>) -> SessionOutcome<T> {
    match asked {
        Ok(other) => SessionOutcome::Unreadable(unexpected(&other).to_string()),
        Err(AskError::Refused(why)) if why.is(refusal::GONE) => SessionOutcome::Absent,
        Err(AskError::Refused(why)) if why.is(refusal::RUNNING) => SessionOutcome::Running,
        Err(AskError::Refused(why)) if why.is(refusal::UNCLEAR) => SessionOutcome::Unclear(why.reason),
        Err(AskError::Refused(why)) if why.passing => SessionOutcome::Busy(why.reason),
        Err(AskError::Refused(why)) if why.is(refusal::UNTRUSTED) => SessionOutcome::Untrusted(why.reason),
        Err(AskError::Refused(why)) => SessionOutcome::Refused(why.reason),
        Err(AskError::NotSent) => SessionOutcome::NotSent,
        Err(AskError::Closed | AskError::Expired) => SessionOutcome::Unanswered,
        Err(AskError::Unsupported(why)) => SessionOutcome::Unsupported(why),
        Err(AskError::Unreadable(reason)) => SessionOutcome::Unreadable(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_that_failed_says_why_in_the_agents_own_terms() {
        let refused = Refusal::coded(refusal::NOT_STARTED, "words");
        let why = LaunchError::NotFound("/bin/claude".into());
        let told = refused
            .clone()
            .with(stored_reply::WHY, serde_json::to_value(&why).unwrap());
        assert_eq!(launch_error(&told), Some(why));
        assert_eq!(launch_error(&refused), Some(LaunchError::Start("words".into())));
        assert_eq!(launch_error(&Refusal::of(refusal::BUSY)), None);
    }

    #[test]
    fn each_answer_of_the_server_is_told_apart() {
        let answered: SessionOutcome<u64> = outcome(Ok(Reply::Answer(Content::of(&4).ok())));
        assert_eq!(answered, SessionOutcome::Answered(4));
        let refused = |code: &str| outcome::<u64>(Err(AskError::Refused(Refusal::coded(code, "u"))));
        assert_eq!(refused(refusal::GONE), SessionOutcome::Absent);
        assert!(refused(refusal::RUNNING).is_open());
        assert_eq!(refused(refusal::UNCLEAR), SessionOutcome::Unclear("u".into()));
        assert_eq!(refused(refusal::UNTRUSTED), SessionOutcome::Untrusted("u".into()));
        assert_eq!(refused("a newer one"), SessionOutcome::Refused("u".into()));
        assert_eq!(
            outcome::<u64>(Err(AskError::Refused("busy".into()))),
            SessionOutcome::Refused("busy".into())
        );
        let busy = outcome::<u64>(Err(AskError::Refused(Refusal::coded(refusal::NOT_WOKEN, "n"))));
        assert_eq!(busy, SessionOutcome::Busy("n".into()));
        assert!(busy.is_open(), "it did not run and may on another try (E473)");
        assert_eq!(outcome::<u64>(Err(AskError::NotSent)), SessionOutcome::NotSent);
        assert!(outcome::<u64>(Err(AskError::Expired)).is_open());
        assert!(outcome::<u64>(Err(AskError::Closed)).is_open());
        assert!(matches!(
            outcome::<u64>(Ok(Reply::Answer(Content::of("x").ok()))),
            SessionOutcome::Unreadable(_)
        ));
        assert!(matches!(outcome::<u64>(Ok(Reply::Done)), SessionOutcome::Unreadable(_)));
        assert_eq!(
            outcome::<u64>(Err(AskError::Unsupported("u".into()))),
            SessionOutcome::Unsupported("u".into())
        );
    }
}

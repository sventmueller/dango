//! The way to a session another process runs for the tabs: the app's server, a remote machine's, or the factory's
//! registry in either (E289, E291), each carrying a session's commands and its handle's calls its own way.

use std::time::Duration;

use ide_agent_host::reach::Unreached;
use ide_server_client::{AskError, Client, Expected, Front, SessionOutcome, Turn};
use ide_session::{Command, HandleCall, HandleReply, Reply};
use ide_wire::{Call, Content, Refusal, Reply as WireReply, SessionEntry, refusal};

/// How a session's calls reach the process that runs it; blocks, so never on the main thread.
pub trait Way: Send + Sync {
    /// The reply to `command` on session `id`, sent without an id.
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached>;
    /// The outcome of `command` on session `id` under `once`, which the other side runs at most once (E424); `None`
    /// where it does not, as for a command of the factory's registry that only reads.
    fn once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> Option<SessionOutcome<Reply>>;
    /// Whether the other side runs a command sent again under its id at most once (E424).
    fn runs_once(&self) -> bool {
        false
    }
    /// How long the other side is asked after an id, well inside the time it remembers one (F12).
    fn asks_within(&self) -> Duration {
        ide_agent_host::reach::ASK_WITHIN
    }
    /// The answer to the handle's `call` on session `id`; `None` where none came.
    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply>;
    /// The outcome of the handle's `call` on session `id` under `once`, which the other side runs at most once
    /// (E424); `None` where it does not.
    fn handle_once(
        &self,
        _id: u64,
        _once: &str,
        _call: &HandleCall,
        _wait: Duration,
    ) -> Option<SessionOutcome<HandleReply>> {
        None
    }
    /// The session the agent knows as `resume`; [`Unreached::Unanswered`] where the other side did not say what it
    /// runs, which is no word that the session is gone.
    fn running(&self, resume: &str, wait: Duration) -> Result<Option<u64>, Unreached> {
        let sessions = self.sessions(wait).ok_or(Unreached::Unanswered)?;
        Ok((sessions.into_iter())
            .find(|entry| entry.resume.as_deref() == Some(resume))
            .map(|entry| entry.id))
    }
    /// Every session the other side runs with the agent's id and whether it sleeps, read without waking one; `None`
    /// where it cannot say or did not answer.
    fn sessions(&self, _wait: Duration) -> Option<Vec<SessionEntry>> {
        None
    }
    /// Ends session `id` there.
    fn end(&self, id: u64, wait: Duration);
    /// Waits for the turn of a session, on screen or not, to have a whole thread sent on the way's connection (E471);
    /// `None` where threads take no turns.
    fn turn(&self, _front: &Front) -> Option<Turn> {
        None
    }
    /// Announces that the session will take a turn.
    fn expect_turn(&self, _front: &Front) -> Option<Expected> {
        None
    }
    /// Whether the connection still carries calls.
    fn is_open(&self) -> bool {
        true
    }
}

/// What a call's failure means for the tab.
pub(super) fn unreached(error: &AskError) -> Unreached {
    match error {
        AskError::NotSent => Unreached::Unreachable,
        AskError::Closed | AskError::Expired => Unreached::Unanswered,
        // It did not run now, which says nothing of the session (E473).
        AskError::Refused(why) if why.passing => Unreached::Unreachable,
        AskError::Refused(_) => Unreached::Gone,
        AskError::Unsupported(why) => not_taken(why),
        AskError::Unreadable(_) => Unreached::Mismatch,
    }
}

/// What a call the server does not take for `why` means: one it does not know fails alone (E486), one it could not read
/// says that the two do not understand each other.
pub(super) fn not_taken(why: &Refusal) -> Unreached {
    if why.is(refusal::UNKNOWN) {
        Unreached::Unsupported
    } else {
        Unreached::Mismatch
    }
}

impl Way for Client {
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached> {
        let command = Content::of(command).map_err(|_| Unreached::Mismatch)?;
        match self.ask(
            Call::Session {
                id,
                command,
                once: None,
            },
            wait,
        ) {
            Ok(WireReply::Answer(Some(answer))) => answer.read().map_err(|_| Unreached::Mismatch),
            Ok(_) => Err(Unreached::Gone),
            Err(error) => Err(unreached(&error)),
        }
    }

    fn once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> Option<SessionOutcome<Reply>> {
        Some(self.command_once(id, once, command, wait))
    }

    fn runs_once(&self) -> bool {
        true
    }

    fn asks_within(&self) -> Duration {
        self.remembers_for().unwrap_or(ide_agent_host::reach::ASK_WITHIN)
    }

    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply> {
        let call = Content::of(call).ok()?;
        match self.ask(Call::SessionHandle { id, call, once: None }, wait) {
            Ok(WireReply::Answer(Some(answer))) => answer.read().ok(),
            _ => None,
        }
    }

    fn handle_once(
        &self,
        id: u64,
        once: &str,
        call: &HandleCall,
        wait: Duration,
    ) -> Option<SessionOutcome<HandleReply>> {
        Some(Client::handle_once(self, id, once, call, wait))
    }

    fn sessions(&self, wait: Duration) -> Option<Vec<SessionEntry>> {
        self.session_list(wait).ok().map(|list| list.sessions)
    }

    fn end(&self, id: u64, wait: Duration) {
        let _ = self.ask(Call::EndSession { id }, wait);
    }

    fn turn(&self, front: &Front) -> Option<Turn> {
        Some(self.turns().take(front))
    }

    fn expect_turn(&self, front: &Front) -> Option<Expected> {
        Some(self.turns().expect(front))
    }

    fn is_open(&self) -> bool {
        Client::is_open(self)
    }
}

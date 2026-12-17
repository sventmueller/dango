//! The way to a session another process runs for the tabs: the app's server, a remote machine's, or the factory's
//! registry in either (E289, E291), each carrying a session's commands and its handle's calls its own way.

use std::time::Duration;

use ide_server::{Client, SessionOutcome};
use ide_session::{Command, HandleCall, HandleReply, Reply};
use ide_ui_agent::Unreached;
use ide_wire::{Call, Reply as WireReply};

/// How a session's calls reach the process that runs it; blocks, so never on the main thread.
pub(crate) trait Way: Send + Sync {
    /// The reply to `command` on session `id`, sent without an id.
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached>;
    /// The outcome of `command` on session `id` under `once`, which the other side runs at most once (E424); `None`
    /// where it keeps no ids, as an older server (R158).
    fn once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> Option<SessionOutcome<Reply>>;
    /// Whether the other side keeps the ids of commands and the revisions of feeds (E424, E427).
    fn keeps_ids(&self) -> bool;
    /// The answer to the handle's `call` on session `id`; `None` where none came.
    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply>;
    /// The outcome of the handle's `call` on session `id` under `once`, which the other side runs at most once
    /// (E424); `None` where it keeps no ids.
    fn handle_once(
        &self,
        _id: u64,
        _once: &str,
        _call: &HandleCall,
        _wait: Duration,
    ) -> Option<SessionOutcome<HandleReply>> {
        None
    }
    /// The session the agent knows as `resume`, where the other side can say.
    fn running(&self, resume: &str, wait: Duration) -> Option<u64>;
    /// Ends session `id` there.
    fn end(&self, id: u64, wait: Duration);
}

impl Way for Client {
    fn plain(&self, id: u64, command: &Command, wait: Duration) -> Result<Reply, Unreached> {
        let text = serde_json::to_string(command).map_err(|_| Unreached::Mismatch)?;
        match self.ask(Call::Session { id, command: text }, wait) {
            Ok(WireReply::Answer(Some(text))) => serde_json::from_str(&text).map_err(|_| Unreached::Mismatch),
            Ok(_) => Err(Unreached::Gone),
            Err(error) => Err(super::calls::unreached(&error)),
        }
    }

    fn once(&self, id: u64, once: &str, command: &Command, wait: Duration) -> Option<SessionOutcome<Reply>> {
        self.keeps_ids().then(|| self.command_once(id, once, command, wait))
    }

    fn keeps_ids(&self) -> bool {
        Client::keeps_ids(self)
    }

    fn handle(&self, id: u64, call: &HandleCall, wait: Duration) -> Option<HandleReply> {
        let text = serde_json::to_string(call).ok()?;
        match self.ask(Call::SessionHandle { id, call: text }, wait) {
            Ok(WireReply::Answer(Some(text))) => serde_json::from_str(&text).ok(),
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
        self.keeps_ids()
            .then(|| Client::handle_once(self, id, once, call, wait))
    }

    fn running(&self, resume: &str, wait: Duration) -> Option<u64> {
        let sessions = self.session_list(wait).ok()?;
        (sessions.into_iter())
            .find(|entry| entry.resume.as_deref() == Some(resume))
            .map(|entry| entry.id)
    }

    fn end(&self, id: u64, wait: Duration) {
        let _ = self.ask(Call::EndSession { id }, wait);
    }
}

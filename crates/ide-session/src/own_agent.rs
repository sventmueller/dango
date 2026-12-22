//! The app's own agent (E6) behind the calls every session takes, which only Dango has (phase 15 G5): its session,
//! started from its configuration or the conversation its store kept, with an order's policy where it works on one.

use std::sync::Arc;
use std::time::Duration;

use ide_agent_core::{Acceptance, AgentError, AgentSession, Choice, ErrorKind, OptionAnswers, PromptSigns};
use ide_core::explain::Explain;
use ide_thread::{Thread, Update, UserMessage};

use crate::backend::Backend;
use crate::inbox::{Inbound, Inbox};
use crate::launch::LaunchError;
use crate::start::Common;

ide_core::json::named_field!(switched, on);
ide_core::json::named_field!(of_profile, profile);
ide_core::json::named_field!(of_approval, approval);

/// What a view changes of the own agent's policy, as data, so the session may run in the server (E291); every command
/// is answered with the policy as it is then.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnCommand {
    SetProfile(#[serde(with = "of_profile")] ide_agent::Profile),
    SetApproval(#[serde(with = "of_approval")] ide_agent::Approval),
    /// Switches the thread's sandbox, which holds from the next tool call.
    SetSandbox(#[serde(with = "switched")] bool),
    /// Takes back the rights beyond the sandbox the user granted the thread.
    RevokeGrants,
    /// Changes nothing.
    Policy,
}

impl OwnCommand {
    /// Runs the command on `session`; its policy then.
    pub(crate) fn run(self, session: &ide_agent::Session) -> ide_agent::Policy {
        match self {
            OwnCommand::SetProfile(profile) => session.set_profile(profile),
            OwnCommand::SetApproval(approval) => session.set_approval(approval),
            OwnCommand::SetSandbox(on) => session.set_sandbox(on),
            OwnCommand::RevokeGrants => session.revoke_grants(),
            OwnCommand::Policy => {}
        }
        session.policy()
    }
}

/// The own agent's session as the driver drives it.
pub(crate) struct Own(pub(crate) ide_agent::Session);

impl AgentSession for Own {
    fn thread(&self) -> Arc<Thread> {
        Arc::new(self.0.snapshot())
    }

    fn is_ready(&self) -> bool {
        true
    }

    fn is_ended(&self) -> bool {
        false
    }

    fn busy(&self) -> bool {
        self.0.is_running()
    }

    fn submit(&self, message: UserMessage) -> Result<Option<String>, AgentError> {
        self.0.send(message).map(|()| None).map_err(|e| own_error(&e))
    }

    fn cancel(&self) {
        self.0.cancel();
    }

    fn stop(&self, _grace: Duration) {
        self.0.stop();
    }

    fn tell(&self, updates: Vec<Update>) {
        self.0.apply(updates);
    }

    fn prompt_signs(&self) -> Option<&dyn PromptSigns> {
        Some(self)
    }

    fn option_answers(&self) -> Option<&dyn OptionAnswers> {
        Some(self)
    }
}

impl PromptSigns for Own {
    fn handed(&self) -> Option<String> {
        self.0.handed()
    }

    fn acceptance(&self, key: &str) -> Acceptance {
        self.0.acceptance(key)
    }
}

impl OptionAnswers for Own {
    fn answer_option(&self, request: &str, choice: Choice) -> Result<(), AgentError> {
        let choice = match choice {
            Choice::Option(at) => ide_agent::Choice::Option(at),
            Choice::Dismiss => ide_agent::Choice::Dismiss,
        };
        self.0.answer(request, choice).map_err(|e| own_error(&e))
    }
}

/// The own agent's `error` as the driver takes it.
fn own_error(error: &ide_agent::SessionError) -> AgentError {
    let kind = match error {
        ide_agent::SessionError::Busy => ErrorKind::Busy,
        ide_agent::SessionError::Closed => ErrorKind::Closed,
        ide_agent::SessionError::NoRequest => ErrorKind::Failed,
    };
    AgentError::new(kind, error.explain())
}

/// What the own agent tells `inbox`.
fn sink(inbox: &Arc<Inbox>) -> impl Fn(ide_agent::Event) + Send + Sync + 'static {
    let inbox = inbox.clone();
    move |event| match event {
        ide_agent::Event::Changed(changes) => inbox.changed(changes),
        ide_agent::Event::Failed(why) => inbox.push(Inbound::Failed {
            message: why,
            kind: ide_agent_core::FailureKind::Other,
        }),
        ide_agent::Event::RuleAdded(rule) => inbox.push(Inbound::RuleAdded(rule)),
    }
}

/// The own agent of `backend` going on with its conversation in a new session, which tells `inbox`; `None` on the other
/// paths.
pub(crate) fn renew(backend: &Backend, inbox: &Arc<Inbox>) -> Option<Backend> {
    let own = backend.get::<Own>()?;
    Some(Backend::new(Own(own.0.renew(sink(inbox)))))
}

/// The own agent's session; with `stored`, the conversation the caller read from its store goes on.
pub(crate) fn start(
    mut config: ide_agent::Config,
    stored: Option<ide_agent::store::Stored>,
    common: Common,
    inbox: &Arc<Inbox>,
) -> Result<Backend, LaunchError> {
    #[cfg(feature = "orders")]
    crate::start::order::own(&mut config, &common)?;
    if let Some(model) = common.model {
        config.model = model;
    }
    if common.effort.is_some() {
        config.effort = common.effort;
    }
    config.thread = common.thread.id().clone();
    let session = match stored {
        Some(stored) => ide_agent::Session::resume_stored(config, stored, sink(inbox)),
        None if common.resume.is_some() => {
            ide_agent::Session::resume(config, sink(inbox)).map_err(|e| LaunchError::Start(format!("{e:?}")))?
        }
        None => ide_agent::Session::start(config, sink(inbox)),
    };
    Ok(Backend::new(Own(session)))
}

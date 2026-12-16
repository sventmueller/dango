//! The app's own agent (E6) behind the calls every session takes, which only Dango has (phase 15 G5): its session,
//! started from its configuration or the conversation its store kept, with an order's policy where it works on one.

use std::sync::Arc;
use std::time::Duration;

use ide_agent_core::{AgentError, AgentSession, Choice, ErrorKind};
use ide_core::explain::Explain;
use ide_thread::{Thread, UserMessage};

use crate::backend::Backend;
use crate::inbox::{Inbound, Inbox};
use crate::launch::LaunchError;
use crate::start::Common;

/// What a view changes or reads of the own agent's session, as data, so the session may run in the server (E291).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnCommand {
    /// Switches the model, with its price and context window as its endpoint lists them.
    SetModel {
        model: String,
        price: Option<ide_agent::Price>,
        context: Option<u64>,
    },
    /// The reasoning effort; the provider's own when `None`.
    SetEffort(Option<String>),
    SetProfile(ide_agent::Profile),
    SetApproval(ide_agent::Approval),
    /// Switches the thread's sandbox, which holds from the next tool call.
    SetSandbox(bool),
    /// Takes back the rights beyond the sandbox the user granted the thread.
    RevokeGrants,
    /// Reads the policy, answered with `Reply::Policy`.
    Policy,
}

impl OwnCommand {
    /// Runs the command on `session`; the policy for [`OwnCommand::Policy`].
    pub(crate) fn run(self, session: &ide_agent::Session) -> Option<ide_agent::Policy> {
        match self {
            OwnCommand::SetModel { model, price, context } => session.set_model(&model, price, context),
            OwnCommand::SetEffort(effort) => session.set_effort(effort.as_deref()),
            OwnCommand::SetProfile(profile) => session.set_profile(profile),
            OwnCommand::SetApproval(approval) => session.set_approval(approval),
            OwnCommand::SetSandbox(on) => session.set_sandbox(on),
            OwnCommand::RevokeGrants => session.revoke_grants(),
            OwnCommand::Policy => return Some(session.policy()),
        }
        None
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

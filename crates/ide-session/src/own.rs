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

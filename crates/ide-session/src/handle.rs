//! A view's handle on a running session for what the driver's calls leave out and only some paths offer: Remote
//! Control, the plan's usage, the context window, a background task's output, the permission mode and the effort, a
//! sign-in, and releasing an idle process. What a path does not offer answers that it cannot, or nothing.

use std::time::SystemTime;

use ide_agent_core::{AgentError, AgentSession, ErrorKind};
use ide_core::explain::{Explain, Explained};
use ide_core::json::{As, List, Readable, Time, named_fields};
use ide_core::unknown::reads_unknown_as;
use ide_process::ProcessId;
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::path::PathKind;

mod remote;

pub(crate) use remote::Remote;
pub use remote::{HandleCall, HandleLink, HandleReply};
use remote::{outcome, signed_in};

/// A running session of one of the four paths; clones share it.
#[derive(Clone)]
pub struct Handle(Inner);

#[derive(Clone)]
pub(crate) enum Inner {
    Claude(ide_claude::Session),
    Codex(ide_codex::Session),
    OpenCode(ide_opencode::Session),
    Acp(ide_acp::Session),
    Remote(Remote),
}

impl Handle {
    /// The handle of the session behind `backend`; none for the scripted session and a played recording.
    pub(crate) fn of(backend: &crate::backend::Backend) -> Option<Handle> {
        let inner = if let Some(session) = backend.get::<ide_claude::Session>() {
            Inner::Claude(session.clone())
        } else if let Some(session) = backend.get::<ide_codex::Session>() {
            Inner::Codex(session.clone())
        } else if let Some(session) = backend.get::<ide_opencode::Session>() {
            Inner::OpenCode(session.clone())
        } else {
            Inner::Acp(backend.get::<ide_acp::Session>()?.clone())
        };
        Some(Handle(inner))
    }

    pub(crate) fn inner(&self) -> &Inner {
        &self.0
    }

    fn session(&self) -> Result<&dyn AgentSession, &Remote> {
        match &self.0 {
            Inner::Claude(session) => Ok(session),
            Inner::Codex(session) => Ok(session),
            Inner::OpenCode(session) => Ok(session),
            Inner::Acp(session) => Ok(session),
            Inner::Remote(remote) => Err(remote),
        }
    }

    pub fn kind(&self) -> PathKind {
        match self.0 {
            Inner::Claude(_) => PathKind::Claude,
            Inner::Codex(_) => PathKind::Codex,
            Inner::OpenCode(_) => PathKind::OpenCode,
            Inner::Acp(_) => PathKind::Acp,
            Inner::Remote(ref remote) => remote.kind,
        }
    }

    /// Whether the session is open and takes prompts.
    pub fn is_ready(&self) -> bool {
        self.session()
            .map_or_else(|remote| remote.flag(HandleCall::IsReady), |session| session.is_ready())
    }

    pub fn is_ended(&self) -> bool {
        self.session()
            .map_or_else(|remote| remote.flag(HandleCall::IsEnded), |session| session.is_ended())
    }

    /// The agent's id of the session, once it has one.
    pub fn session_id(&self) -> Option<String> {
        match &self.0 {
            Inner::Claude(session) => session.thread().session().map(str::to_string),
            Inner::Codex(session) => session.session_id(),
            Inner::OpenCode(session) => session.session_id(),
            Inner::Acp(session) => session.session_id(),
            Inner::Remote(remote) => remote.text(HandleCall::SessionId),
        }
    }

    pub fn remote_control(&self) -> RemoteControl {
        match &self.0 {
            Inner::Claude(session) => RemoteControl::of_claude(session.remote_control()),
            Inner::Codex(session) => RemoteControl::of_codex(session.remote_control()),
            Inner::Remote(remote) => remote.remote_control(),
            Inner::OpenCode(_) | Inner::Acp(_) => RemoteControl::Unavailable,
        }
    }

    /// Connects the session to Remote Control or disconnects it, where the session itself does so.
    pub fn set_remote_control(&self, on: bool) {
        match &self.0 {
            Inner::Claude(session) => session.set_remote_control(on),
            Inner::Remote(remote) => remote.send(HandleCall::SetRemoteControl(on)),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => {}
        }
    }

    /// Switches the Remote Control that reaches the session on or off, in the process that runs it; `done` hears how it
    /// went, on another thread where the agent answers later.
    fn switch_remote(&self, on: bool, done: impl FnOnce(Result<(), Explained>) + Send + 'static) {
        match &self.0 {
            Inner::Claude(session) => {
                session.set_remote_control(on);
                done(Ok(()));
            }
            Inner::Codex(_) if on => done(self.start_remote()),
            Inner::Codex(session) => match session.disable_remote_control() {
                Ok(reply) => reply.then(move |result| done(result.map(drop).map_err(|error| Explained::of(&error)))),
                Err(error) => done(Err(Explained::of(&error))),
            },
            Inner::OpenCode(_) | Inner::Acp(_) | Inner::Remote(_) => done(Err(crate::manage::unavailable())),
        }
    }

    /// Asks for the plan's usage windows and hands them to `done` on another thread; none where the path cannot tell
    /// them or the answer failed.
    pub fn usage(&self, done: impl FnOnce(Option<Vec<UsageWindow>>) + Send + 'static) {
        let session = match &self.0 {
            Inner::Claude(session) => session,
            Inner::Remote(remote) => {
                let read = |reply| match reply {
                    Some(HandleReply::Usage(usage)) => usage,
                    _ => None,
                };
                return remote.then(HandleCall::Usage, read, done);
            }
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => return done(None),
        };
        session.usage().then(move |result| {
            done(result.ok().map(|report| {
                report
                    .windows
                    .into_iter()
                    .map(|window| UsageWindow {
                        name: window.name,
                        utilization: window.utilization,
                        resets_at: window.resets_at.as_deref().and_then(crate::iso::read),
                    })
                    .collect()
            }));
        });
    }

    /// Has the session count exactly what fills its context window, which it then keeps on the thread.
    pub fn refresh_context(&self) {
        match &self.0 {
            Inner::Claude(session) => drop(session.context_usage(ide_claude::control::ContextCount::Exact)),
            Inner::Remote(remote) => remote.send(HandleCall::RefreshContext),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => {}
        }
    }

    /// Asks for the output of the background task `task` and hands it to `done` on another thread; none where the
    /// path cannot tell it or the answer failed.
    pub fn task_output(&self, task: &str, done: impl FnOnce(Option<String>) + Send + 'static) {
        match &self.0 {
            Inner::Claude(session) => session
                .task_output(task)
                .then(move |output| done(output.ok().map(|o| o.output))),
            Inner::Remote(remote) => {
                let read = |reply| match reply {
                    Some(HandleReply::Text(output)) => output,
                    _ => None,
                };
                remote.then(HandleCall::TaskOutput(task.to_string()), read, done);
            }
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => done(None),
        }
    }

    /// Moves the running tool call `call` to the background, where the path can.
    pub fn background(&self, call: &str) {
        match &self.0 {
            Inner::Claude(session) => session.report(session.background(Some(call))),
            Inner::Remote(remote) => remote.send(HandleCall::Background(call.to_string())),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => {}
        }
    }

    /// Switches the session's permission mode to `mode`, as the CLI names it; `refused` gets the reason in the user's
    /// words when the session says no.
    pub fn set_permission_mode(&self, mode: &str, refused: impl FnOnce(String) + Send + 'static) {
        match &self.0 {
            Inner::Claude(session) => session
                .set_permission_mode(ide_claude::PermissionMode::from(mode))
                .then(move |answer| {
                    if let Err(error) = answer {
                        refused(error.explain());
                    }
                }),
            Inner::Remote(remote) => {
                let read = |reply| match reply {
                    Some(HandleReply::Refused(why)) => Some(why),
                    _ => None,
                };
                let refused = |why: Option<String>| {
                    if let Some(why) = why {
                        refused(why);
                    }
                };
                remote.then(HandleCall::SetPermissionMode(mode.to_string()), read, refused);
            }
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => {}
        }
    }

    /// Switches the session's reasoning effort to `level`, where the path can while it runs.
    pub fn set_effort(&self, level: &str) {
        match &self.0 {
            Inner::Claude(session) => session.report(session.set_effort(ide_claude::Effort::from(level))),
            Inner::Remote(remote) => remote.send(HandleCall::SetEffort(level.to_string())),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => {}
        }
    }

    /// Signs in with the agent's method `method`, which the agent runs itself; on another path than ACP, as if the
    /// session had ended.
    pub fn authenticate(&self, method: &str) -> Result<(), AgentError> {
        match &self.0 {
            Inner::Acp(session) => session.authenticate(method).map_err(|e| AgentError::explained(&e)),
            Inner::Remote(remote) => remote.authenticate(method),
            Inner::Claude(_) | Inner::Codex(_) | Inner::OpenCode(_) => Err(not_signed_in()),
        }
    }

    /// As [`Handle::authenticate`], with the outcome for `done`: at once in this process, from another thread where
    /// the server runs the session, so the main thread never waits for it (E430).
    pub fn authenticate_then(&self, method: &str, done: impl FnOnce(Result<(), AgentError>) + Send + 'static) {
        match &self.0 {
            Inner::Remote(remote) => remote.then(HandleCall::Authenticate(method.to_string()), signed_in, done),
            Inner::Claude(_) | Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => done(self.authenticate(method)),
        }
    }

    /// Whether the session may be released while it rests and resumed later.
    pub(crate) fn can_park(&self) -> bool {
        match &self.0 {
            Inner::Claude(session) => session.can_park(),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) | Inner::Remote(_) => false,
        }
    }

    /// Whether another process, the server, runs the session.
    pub fn runs_elsewhere(&self) -> bool {
        self.session().is_err()
    }

    pub fn process_id(&self) -> Option<ProcessId> {
        match &self.0 {
            Inner::Claude(session) => Some(session.process_id()),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) | Inner::Remote(_) => None,
        }
    }

    /// Whether the agent still runs work of its own, such as a command it started; this asks the supervisor or the
    /// server, which may take a moment. A server that does not answer counts as running work.
    pub fn has_process_work(&self) -> bool {
        match &self.0 {
            Inner::Claude(session) => session.has_process_work(),
            Inner::Remote(remote) => remote.call(HandleCall::HasProcessWork) != Some(HandleReply::Flag(false)),
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => false,
        }
    }

    /// Has the server that runs the session end it if it rests; whether it did. This waits for the server.
    pub fn release(&self) -> bool {
        self.session()
            .map_or_else(|remote| remote.flag(HandleCall::Release), |_| false)
    }

    /// Whether the session runs in the shared server Remote Control reaches.
    pub fn shares_remote(&self) -> bool {
        match &self.0 {
            Inner::Codex(session) => session.launch().shared,
            Inner::Remote(remote) => remote.flag(HandleCall::SharesRemote),
            Inner::Claude(_) | Inner::OpenCode(_) | Inner::Acp(_) => false,
        }
    }

    /// Starts the Mac's shared server with Remote Control on, for a session that joins it once it starts again. This
    /// runs the agent's program, so it runs off the main thread.
    pub fn start_remote(&self) -> Result<(), Explained> {
        match &self.0 {
            Inner::Codex(session) => {
                let launch = session.launch();
                ide_codex::remote::start(ide_process::Supervisor::global(), &launch.program, &launch.env)
                    .map(drop)
                    .map_err(|error| Explained::of(&error))
            }
            Inner::Remote(remote) => remote.start_remote(),
            Inner::Claude(_) | Inner::OpenCode(_) | Inner::Acp(_) => Err(crate::words::gone()),
        }
    }

    /// Pairs a phone with the Mac's shared server: the code the user types on it and when it stops working. This
    /// runs the agent's program, so it runs off the main thread.
    pub fn pair_phone(&self) -> Result<Pairing, AgentError> {
        match &self.0 {
            Inner::Codex(session) => {
                let launch = session.launch();
                ide_codex::remote::pair(ide_process::Supervisor::global(), &launch.program, &launch.env)
                    .map(|pairing| Pairing {
                        code: pairing.code,
                        expires: pairing.expires,
                    })
                    .map_err(|error| AgentError::explained(&error))
            }
            Inner::Remote(remote) => remote.pair_phone(),
            Inner::Claude(_) | Inner::OpenCode(_) | Inner::Acp(_) => {
                Err(AgentError::new(ErrorKind::Closed, crate::words::gone().0))
            }
        }
    }

    /// Turns the shared server's Remote Control off; `failed` gets the reason in the user's words where it did not.
    /// False where the session cannot.
    pub fn disable_remote(&self, failed: impl FnOnce(String) + Send + 'static) -> bool {
        match &self.0 {
            Inner::Codex(session) => {
                let Ok(reply) = session.disable_remote_control() else {
                    return false;
                };
                reply.then(move |result| {
                    if let Err(error) = result {
                        failed(error.explain());
                    }
                });
                true
            }
            Inner::Remote(remote) => {
                let shares = remote.kind.traits().shares_server;
                if shares {
                    remote.then(HandleCall::SetRemoteControl(false), outcome, |switched| {
                        if let Err(why) = switched {
                            failed(why.0);
                        }
                    });
                }
                shares
            }
            Inner::Claude(_) | Inner::OpenCode(_) | Inner::Acp(_) => false,
        }
    }

    /// The agent's own commands where its path lists them apart from its settings, as OpenCode does, each with what
    /// it does.
    pub fn commands(&self) -> Option<Vec<(String, String)>> {
        let session = match &self.0 {
            Inner::OpenCode(session) => session,
            Inner::Remote(remote) => return remote.commands(),
            Inner::Claude(_) | Inner::Codex(_) | Inner::Acp(_) => return None,
        };
        let caps = session.capabilities();
        Some(
            (caps.commands.iter())
                .map(|c| (c.name.clone(), c.description.clone().unwrap_or_default()))
                .collect(),
        )
    }

    /// Runs the agent's own command `name` with `text` as a turn; none where the path has no way for commands, so the
    /// command goes to the agent as typed text.
    pub fn run_command(&self, name: &str, text: &str) -> Option<Result<(), Explained>> {
        match &self.0 {
            Inner::OpenCode(session) => Some(session.run_command(name, text).map_err(|error| Explained::of(&error))),
            Inner::Remote(remote) => remote.run_command(name, text),
            Inner::Claude(_) | Inner::Codex(_) | Inner::Acp(_) => None,
        }
    }

    /// Whether the agent's own commands run through [`Handle::run_command_then`] rather than as typed text.
    pub fn runs_commands(&self) -> bool {
        self.kind().traits().runs_commands
    }

    /// As [`Handle::run_command`], with the outcome for `done`: at once in this process, from another thread where
    /// the server runs the session (E430); none where the path has no way for commands.
    pub fn run_command_then(
        &self,
        name: &str,
        text: &str,
        done: impl FnOnce(Option<Result<(), Explained>>) + Send + 'static,
    ) {
        let Err(remote) = self.session() else {
            return done(self.run_command(name, text));
        };
        let call = HandleCall::RunCommand {
            name: name.to_string(),
            text: text.to_string(),
        };
        let read = |reply| match reply {
            Some(HandleReply::Ran(ran)) => ran,
            _ => Some(Err(crate::words::gone())),
        };
        remote.then(call, read, done);
    }

    /// Has the agent drop the turn `turn` and every later one from the thread it keeps, as Codex and OpenCode do;
    /// `done` gets the outcome on another thread. False for an agent that keeps no such thread.
    pub fn revert(&self, turn: &str, done: impl FnOnce(Result<(), Explained>) + Send + 'static) -> bool {
        match &self.0 {
            Inner::Codex(session) => {
                match session.revert(turn) {
                    Ok(reply) => reply.then(move |result| done(result.map_err(|error| Explained::of(&error)))),
                    Err(error) => done(Err(Explained::of(&error))),
                }
                true
            }
            Inner::OpenCode(session) => {
                let commit = session.clone();
                session.revert_stage(turn, false).then(move |staged| match staged {
                    Ok(_) => commit
                        .revert_commit()
                        .then(move |result| done(result.map_err(|error| Explained::of(&error)))),
                    Err(error) => done(Err(Explained::of(&error))),
                });
                true
            }
            Inner::Remote(remote) if remote.kind.traits().reverts => {
                remote.then(HandleCall::Revert(turn.to_string()), outcome, done);
                true
            }
            Inner::Claude(_) | Inner::Acp(_) | Inner::Remote(_) => false,
        }
    }

    /// Has Claude Code bring the files back to before the prompt `message` from its own file history; `done` gets
    /// the files it changed, or why it could not, on another thread. False on the other paths.
    pub fn rewind_files(
        &self,
        message: &str,
        done: impl FnOnce(Result<Vec<String>, Explained>) + Send + 'static,
    ) -> bool {
        let session = match &self.0 {
            Inner::Claude(session) => session,
            Inner::Remote(remote) if remote.kind.traits().rewinds_files => {
                let read = |reply| match reply {
                    Some(HandleReply::Files(result)) => result,
                    _ => Err(crate::words::gone()),
                };
                remote.then(HandleCall::RewindFiles(message.to_string()), read, done);
                return true;
            }
            Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) | Inner::Remote(_) => return false,
        };
        session.rewind_files(message).then(move |result| {
            done(match result {
                Ok(rewound) if rewound.can_rewind => Ok(rewound.files_changed),
                Ok(rewound) => Err(Explained(rewound.error.unwrap_or_default())),
                Err(error) => Err(Explained::of(&error)),
            });
        });
        true
    }
}

/// What an ACP session that is not there says to a sign-in.
fn not_signed_in() -> AgentError {
    AgentError::explained(&ide_acp::SessionError::Closed)
}

/// What a sign-in says when no session is there to take it.
pub fn no_session_to_sign_in() -> AgentError {
    not_signed_in()
}

/// How a session's Remote Control stands, which reaches the session from a phone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RemoteControl {
    /// The agent does not offer it, or has not said yet.
    #[default]
    Unavailable,
    Off,
    Connecting,
    /// Connected; the session's page, or the name the phone shows for the Mac.
    Connected(String),
    /// The connection failed or broke off; why, in the user's words.
    Failed(String),
    /// Another app of the Mac holds its Remote Control, which allows one connection per Mac; why, in the user's
    /// words.
    Taken(String),
}

reads_unknown_as!(RemoteControl, |_| RemoteControl::Unavailable);

impl RemoteControl {
    fn of_claude(remote: ide_claude::RemoteControl) -> RemoteControl {
        match remote {
            ide_claude::RemoteControl::Unavailable => RemoteControl::Unavailable,
            ide_claude::RemoteControl::Off => RemoteControl::Off,
            ide_claude::RemoteControl::Connecting => RemoteControl::Connecting,
            ide_claude::RemoteControl::Connected(url) => RemoteControl::Connected(url),
            ide_claude::RemoteControl::Failed(why) => RemoteControl::Failed(why),
        }
    }

    fn of_codex(remote: ide_codex::RemoteControl) -> RemoteControl {
        use ide_codex::remote::Failure;
        match remote {
            ide_codex::RemoteControl::Off => RemoteControl::Off,
            ide_codex::RemoteControl::Connecting => RemoteControl::Connecting,
            ide_codex::RemoteControl::Connected(name) => RemoteControl::Connected(name),
            ide_codex::RemoteControl::Failed(failure @ Failure::Taken) => {
                RemoteControl::Taken(failure_text(failure).to_string())
            }
            ide_codex::RemoteControl::Failed(failure) => RemoteControl::Failed(failure_text(failure).to_string()),
        }
    }
}

/// The reason the Remote Control button names for the shared server's `failure`.
fn failure_text(failure: ide_codex::remote::Failure) -> &'static str {
    match failure {
        ide_codex::remote::Failure::Taken => {
            t("Die ChatGPT-App oder ein anderer Codex-Client nutzt Remote Control auf diesem Mac schon")
        }
        ide_codex::remote::Failure::Unknown => t("Codex hat keine Verbindung zu OpenAI"),
    }
}

/// A phone paired with the Mac's shared server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pairing {
    /// What the user types into the agent's app on the phone.
    pub code: String,
    /// When the code stops working.
    #[serde(with = "As::<Time>")]
    pub expires: SystemTime,
}

/// One usage window of the plan.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UsageWindow {
    /// The agent's name for it, such as `five_hour`.
    #[serde(rename = "window", alias = "name")]
    pub name: String,
    /// The share used, in percent.
    #[serde(rename = "percent", alias = "utilization")]
    pub utilization: Option<f64>,
    #[serde(default, with = "As::<Readable<Time>>")]
    pub resets_at: Option<SystemTime>,
}

/// A model the agent's own CLI offers.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ModelChoice {
    /// What switching to it takes.
    pub value: String,
    /// What the user reads.
    pub name: String,
    /// What it is good for.
    pub description: String,
    /// The effort levels it takes; none where the CLI does not say.
    pub efforts: Vec<String>,
}

named_fields! {
    /// A slash command with what it does, empty where the CLI does not say.
    pub(crate) OfferedCommand { name: String, description: String }
}

/// What the agent's own CLI offers beside the settings an ACP agent's session lists: its models, its slash commands
/// and its output styles.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Offer {
    pub models: Vec<ModelChoice>,
    /// The slash commands, by name, with what each does where the CLI says it.
    #[serde(with = "As::<List<OfferedCommand>>")]
    pub commands: Vec<(String, String)>,
    /// The output style in effect.
    pub output_style: Option<String>,
    /// The output styles the user can choose.
    pub output_styles: Vec<String>,
}

impl Offer {
    pub(crate) fn of_claude(caps: ide_claude::Capabilities) -> Offer {
        let commands = if caps.commands.is_empty() {
            caps.slash_commands.into_iter().map(|c| (c, String::new())).collect()
        } else {
            caps.commands.into_iter().map(|c| (c.name, c.description)).collect()
        };
        Offer {
            models: caps
                .models
                .into_iter()
                .map(|m| ModelChoice {
                    value: m.value,
                    name: m.display_name,
                    description: m.description,
                    efforts: m.supported_effort_levels,
                })
                .collect(),
            commands,
            output_style: caps.output_style,
            output_styles: caps.output_styles,
        }
    }

    /// The output style in effect and the ones to choose from, once the CLI announced one.
    pub fn styles(&self) -> Option<(String, Vec<String>)> {
        let current = self.output_style.clone()?;
        Some((current, self.output_styles.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_control_another_app_holds_names_that_app() {
        use ide_codex::remote::Failure;
        let taken = RemoteControl::of_codex(ide_codex::RemoteControl::Failed(Failure::Taken));
        assert!(matches!(&taken, RemoteControl::Taken(why) if why.contains("ChatGPT-App")));
        assert_eq!(
            RemoteControl::of_codex(ide_codex::RemoteControl::Failed(Failure::Unknown)),
            RemoteControl::Failed("Codex hat keine Verbindung zu OpenAI".into())
        );
        assert_eq!(
            RemoteControl::of_claude(ide_claude::RemoteControl::default()),
            RemoteControl::Unavailable
        );
    }

    #[test]
    fn the_commands_the_cli_describes_go_before_its_bare_list() {
        let mut caps = ide_claude::Capabilities::default();
        caps.slash_commands = vec!["compact".into()];
        assert_eq!(
            Offer::of_claude(caps.clone()).commands,
            [("compact".to_string(), String::new())]
        );
        let mut review = ide_claude::control::CommandInfo::default();
        review.name = "review".into();
        review.description = "Reviews".into();
        caps.commands = vec![review];
        assert_eq!(
            Offer::of_claude(caps).commands,
            [("review".to_string(), "Reviews".to_string())]
        );
    }
}

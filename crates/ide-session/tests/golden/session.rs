use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_agent_core::{AgentError, ErrorKind, FailureKind, PlanAnswer};
use ide_session::rule::{RequestKind, Verdict};
use ide_session::{
    AnswerError, Batch, Command, Delivery, Delta, FeedAsk, FeedMark, FeedsRead, Marked, ModelChoice, Offer, Offered,
    OpenedFeed, Outcome, PathKind, PermissionReply, PickedModel, PortableLaunch, PortablePath, Prompt, Reply,
    SendError, SessionState, Signal, TurnEnd, UserChoices,
};
use ide_thread::actor::Actor;
use ide_thread::{
    Answer, Attachment, Capabilities, EntryKind, Held, Lane, Rewind, Thread, ThreadId, Update, UserMessage,
};
use serde::de::DeserializeOwned;
use serde_json::json;

/// The commands only the driver's own process gives, which never cross to the server.
pub(crate) const COMMANDS_NEVER_SENT: [&str; 3] = ["subscribe", "take", "unsubscribe"];

/// The replies only the driver's own process gets.
pub(crate) const REPLIES_NEVER_SENT: [&str; 2] = ["subscribed", "batch"];

/// An id this crate hands out only itself, read as another process gets it.
fn id<T: DeserializeOwned>(number: u64) -> T {
    serde_json::from_value(json!(number)).unwrap()
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_797_684_000 + seconds)
}

fn message() -> UserMessage {
    UserMessage {
        text: "Which beds need water?".into(),
        attachments: vec![Attachment::File {
            path: "/home/ada/garden/beds.md".into(),
            lines: Some((3, 9)),
        }],
        message_id: Some("m-7".into()),
        actor: Some(Actor {
            kind: "phone".into(),
            device: Some("d-2".into()),
            name: Some("Ada's iPhone".into()),
            more: serde_json::Map::new(),
        }),
    }
}

fn prompt() -> Prompt {
    Prompt {
        message: message(),
        schema: Some(json!({"type": "object"})),
        #[cfg(feature = "checkpoints")]
        buffers: vec![("/home/ada/garden/beds.md".into(), b"# Beds".to_vec())],
    }
}

fn thread() -> Thread {
    let mut thread = Thread::new(ThreadId::from("thread-1"), "claude", "/home/ada/garden");
    thread.apply(Update::Title("Beds".into()));
    thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("m-7".into()),
        at: at(1),
        entry: EntryKind::UserMessage(message()),
    });
    thread
}

fn mark() -> FeedMark {
    FeedMark {
        generation: 77,
        base: 3,
        revision: 4,
        lost_signals: 1,
    }
}

fn few_signals() -> Vec<Signal> {
    vec![Signal::Ready, Signal::TurnStarted(id(2))]
}

/// A batch with the whole thread, as a feed's first.
fn whole() -> Marked {
    let batch = Batch {
        thread: Arc::new(thread()),
        changes: Vec::new(),
        signals: few_signals(),
    };
    Marked {
        delta: Delta::Whole(batch),
        mark: mark(),
    }
}

/// A batch with what a message added, as every later one.
fn patch() -> Marked {
    let mut thread = Thread::new(ThreadId::from("thread-1"), "claude", "/home/ada/garden");
    let changes = thread.apply(Update::Put {
        lane: Lane::Main,
        key: Some("m-7".into()),
        at: at(1),
        entry: EntryKind::UserMessage(message()),
    });
    let patch = thread
        .patch_onto(&mut Held::default(), &changes)
        .expect("a patch of the message");
    Marked {
        delta: Delta::Patch {
            patch: Box::new(patch),
            changes,
            signals: few_signals(),
        },
        mark: mark(),
    }
}

fn state() -> SessionState {
    SessionState {
        kind: PathKind::Codex,
        ended: false,
        ready: true,
        takes_prompts: true,
        replay: false,
    }
}

fn offer() -> Offer {
    Offer {
        models: vec![ModelChoice {
            value: "opus".into(),
            name: "Opus".into(),
            description: "For complex work".into(),
            efforts: vec!["low".into(), "high".into()],
        }],
        commands: vec![("compact".into(), "Compacts the conversation".into())],
        output_style: Some("Explanatory".into()),
        output_styles: vec!["Default".into(), "Explanatory".into()],
    }
}

fn settings() -> Capabilities {
    Capabilities {
        protocol_version: Some(1),
        agent: Some(("gemini".into(), Some("Gemini CLI".into()), "0.9.0".into())),
        load_session: true,
        resume_session: true,
        images: true,
        mode: Some("default".into()),
        unknown: vec![("_meta".into(), r#"{"a":1}"#.into())],
        ..Capabilities::default()
    }
}

fn offered() -> Offered {
    Offered {
        offer: Some(offer()),
        settings: Some(settings()),
    }
}

/// A sample of every command.
pub(crate) fn commands() -> Vec<(&'static str, Command)> {
    samples!(Command {
        "state": Command::State => Command::State,
        "subscribe": Command::Subscribe => Command::Subscribe,
        "take": Command::Take(_) => Command::Take(id(5)),
        "unsubscribe": Command::Unsubscribe(_) => Command::Unsubscribe(id(5)),
        "open": Command::Open(_) => Command::Open("notebook-1".into()),
        "read": Command::Read(_) => Command::Read(vec![FeedAsk {
            subscriber: id(31),
            whole: true,
            generation: 77,
        }]),
        "close": Command::Close { .. } => Command::Close {
            subscriber: id(31),
            generation: 77,
        },
        "delivery": Command::Delivery(_) => Command::Delivery(id(2)),
        "thread": Command::Thread => Command::Thread,
        "offer": Command::Offer => Command::Offer,
        "settings": Command::Settings => Command::Settings,
        "set_mode": Command::SetMode(_) => Command::SetMode("plan".into()),
        "set_option": Command::SetOption { .. } => Command::SetOption {
            option: "model".into(),
            value: "gemini-2.5-pro".into(),
        },
        "set_model": Command::SetModel(_) => Command::SetModel(PickedModel {
            context: Some(200_000),
            ..PickedModel::from("opus".to_owned())
        }),
        "set_effort": Command::SetEffort(_) => Command::SetEffort(Some("high".into())),
        #[cfg(not(feature = "checkpoints"))]
        "send": Command::Send(_) => Command::Send(prompt()),
        #[cfg(feature = "checkpoints")]
        "send+checkpoints": Command::Send(_) => Command::Send(prompt()),
        #[cfg(not(feature = "checkpoints"))]
        "join": Command::Join(_) => Command::Join(prompt()),
        #[cfg(feature = "checkpoints")]
        "join+checkpoints": Command::Join(_) => Command::Join(prompt()),
        "steer": Command::Steer(_) => Command::Steer(message()),
        "stop_turn": Command::StopTurn => Command::StopTurn,
        "stop_task": Command::StopTask(_) => Command::StopTask("task-3".into()),
        "answer_permission": Command::AnswerPermission { .. } => Command::AnswerPermission {
            request: "q-1".into(),
            answer: PermissionReply::Deny {
                reason: Some("not the roses".into()),
                stop: false,
            },
        },
        "answer_questions": Command::AnswerQuestions { .. } => Command::AnswerQuestions {
            request: "q-2".into(),
            answers: vec![Answer {
                question: "Which bed?".into(),
                answer: "The tomatoes".into(),
            }],
        },
        "answer_plan": Command::AnswerPlan { .. } => Command::AnswerPlan {
            request: "q-3".into(),
            answer: PlanAnswer::Revise(Some("water first".into())),
        },
        #[cfg(feature = "own-agent")]
        "own+own-agent": Command::Own(_) => Command::Own(ide_session::OwnCommand::SetSandbox(true)),
    })
}

/// A sample of every reply to a command.
pub(crate) fn replies() -> Vec<(&'static str, Reply)> {
    samples!(Reply {
        "state": Reply::State(_) => Reply::State(state()),
        "subscribed": Reply::Subscribed { .. } => Reply::Subscribed {
            subscriber: Some(id(5)),
            kind: PathKind::Claude,
        },
        "batch": Reply::Batch(_) => Reply::Batch(None),
        "thread": Reply::Thread(_) => Reply::Thread(Box::new(thread())),
        "offer": Reply::Offer(_) => Reply::Offer(Some(offer())),
        "settings": Reply::Settings(_) => Reply::Settings(Some(settings())),
        "applied": Reply::Applied(Ok(_)) => Reply::Applied(Ok(())),
        "applied_error": Reply::Applied(Err(_)) => Reply::Applied(Err(AgentError::new(
            ErrorKind::Unsupported,
            "this agent takes no effort",
        ))),
        "sent": Reply::Sent(Ok(_)) => Reply::Sent(Ok(id(2))),
        "sent_error": Reply::Sent(Err(_)) => Reply::Sent(Err(SendError::Full)),
        "steered": Reply::Steered(Ok(_)) => Reply::Steered(Ok(Some("m-8".into()))),
        "steered_error": Reply::Steered(Err(_)) => Reply::Steered(Err(SendError::Refused("no turn runs".into()))),
        "answered": Reply::Answered(Ok(_)) => Reply::Answered(Ok(())),
        "answered_error": Reply::Answered(Err(_)) => Reply::Answered(Err(AnswerError::NoRequest("q-1".into()))),
        "read": Reply::Read(_) => Reply::Read(Box::new(FeedsRead {
            feeds: vec![(id(31), Some(patch())), (id(32), Some(whole())), (id(33), None)],
            state: state(),
            offered: Some(offered()),
            unread: Vec::new(),
        })),
        "opened": Reply::Opened(_) => Reply::Opened(Some(Box::new(OpenedFeed {
            subscriber: id(31),
            first: whole(),
            state: state(),
            offered: offered(),
        }))),
        "delivery": Reply::Delivery(_) => Reply::Delivery(Delivery::Sent(Some("m-7".into()))),
        #[cfg(feature = "own-agent")]
        "policy+own-agent": Reply::Policy(_) => Reply::Policy(Some(ide_agent::Policy {
            profile: ide_agent::Profile::Write,
            approval: ide_agent::Approval::Edits,
            sandbox: true,
            rules: vec![ide_agent::Rule::Command {
                prefix: "cargo test".into(),
            }],
            order: true,
            grants: vec![ide_agent::Grant {
                network: true,
                paths: vec!["/tmp/garden".into()],
            }],
        })),
        "done": Reply::Done => Reply::Done,
    })
}

fn turn_end() -> TurnEnd {
    TurnEnd {
        turn: id(2),
        outcome: Outcome::Failed("the model is overloaded".into()),
        #[cfg(feature = "checkpoints")]
        checkpoint: None,
        running_work: 2,
    }
}

/// A sample of every control event.
pub(crate) fn signals() -> Vec<(&'static str, Signal)> {
    samples!(Signal {
        "ready": Signal::Ready => Signal::Ready,
        "capabilities": Signal::Capabilities => Signal::Capabilities,
        "turn_started": Signal::TurnStarted(_) => Signal::TurnStarted(id(2)),
        #[cfg(not(feature = "checkpoints"))]
        "turn_ended": Signal::TurnEnded(_) => Signal::TurnEnded(turn_end()),
        #[cfg(feature = "checkpoints")]
        "turn_ended+checkpoints": Signal::TurnEnded(_) => Signal::TurnEnded(turn_end()),
        "waiting": Signal::Waiting { .. } => Signal::Waiting {
            request: "q-2".into(),
            kind: RequestKind::Question,
        },
        "decided": Signal::Decided { .. } => Signal::Decided {
            request: "q-1".into(),
            verdict: Verdict::Deny("not the roses".into()),
        },
        "answer_failed": Signal::AnswerFailed { .. } => Signal::AnswerFailed {
            request: "q-1".into(),
            message: "the agent is gone".into(),
        },
        "stream_gap": Signal::StreamGap => Signal::StreamGap,
        "resynced": Signal::Resynced => Signal::Resynced,
        "needs_pause": Signal::NeedsPause(_) => Signal::NeedsPause("the server does not answer".into()),
        #[cfg(not(feature = "checkpoints"))]
        "delivered": Signal::Delivered { .. } => Signal::Delivered {
            turn: id(2),
            sent: Ok(Some("m-7".into())),
        },
        #[cfg(feature = "checkpoints")]
        "delivered+checkpoints": Signal::Delivered { .. } => Signal::Delivered {
            turn: id(2),
            sent: Err(ide_core::explain::Explained("the agent refused it".into())),
            checkpoint: None,
        },
        #[cfg(feature = "checkpoints")]
        "checkpoint_failed+checkpoints": Signal::CheckpointFailed { .. } => Signal::CheckpointFailed {
            turn: id(2),
            message: "the disk is full".into(),
        },
        #[cfg(feature = "own-agent")]
        "rule_added+own-agent": Signal::RuleAdded(_) => Signal::RuleAdded(ide_agent::Rule::Fetch {
            host: "docs.rs".into(),
        }),
        "failed": Signal::Failed { .. } => Signal::Failed {
            message: "sign in first".into(),
            kind: FailureKind::SignIn(Some("the token expired".into())),
        },
        "remote_control": Signal::RemoteControl => Signal::RemoteControl,
        "sign_in": Signal::SignIn { .. } => Signal::SignIn {
            server: Some("github".into()),
            outcome: Err(Some("denied".into())),
        },
        "ended": Signal::Ended { .. } => Signal::Ended {
            stderr: "bye".into(),
        },
    } elsewhere {
        // The checkpoint holds a time only ide-git sets; its form is that of ide-git's checkpoints.
        #[cfg(feature = "checkpoints")]
        Signal::CheckpointFinished { .. },
    })
}

/// A launch for each path.
pub(crate) fn launches() -> Vec<(&'static str, PortableLaunch)> {
    let paths = samples!(PortablePath {
        "claude": PortablePath::Claude { .. } => PortablePath::Claude {
            program: "/usr/local/bin/claude".into(),
            remote_control: Some(true),
            rewind: Some(Rewind {
                fork_at: "f-3".into(),
                drops_turn: "m-4".into(),
            }),
        },
        "codex": PortablePath::Codex { .. } => PortablePath::Codex {
            program: "/usr/local/bin/codex".into(),
            shared: true,
        },
        "open_code": PortablePath::OpenCode { .. } => PortablePath::OpenCode {
            program: "/usr/local/bin/opencode".into(),
        },
        "acp": PortablePath::Acp(_) => PortablePath::Acp(Box::new(acp())),
    } elsewhere {
        // The own agent's launch holds its endpoint's key and stays with the app.
        #[cfg(feature = "own-agent")]
        PortablePath::Own { .. },
    });
    (paths.into_iter()).map(|(name, path)| (name, launch(path))).collect()
}

fn launch(path: PortablePath) -> PortableLaunch {
    PortableLaunch {
        path,
        folder: "/home/ada/garden".into(),
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        model: Some("opus".into()),
        effort: Some("high".into()),
        resume: Some("c-58".into()),
        session_id: Some("0b7c2a52-6c43-4a5e-9a3e-2f1d8f0c9b11".into()),
        thread: Some(thread()),
        trusted: true,
        choices: UserChoices {
            mode: Some("plan".into()),
            sandbox: true,
            freedom: None,
        },
        checkpoints: true,
        there: Some(("/Users/ada/garden".into(), "/home/ada/garden".into())),
        record_traffic: true,
        tools: None,
    }
}

fn acp() -> ide_acp::portable::PortableLaunch {
    ide_acp::portable::PortableLaunch {
        agent: "gemini".into(),
        name: "Gemini CLI".into(),
        program: "/usr/local/bin/gemini".into(),
        args: vec!["--experimental-acp".into()],
        env: vec![("GEMINI_HOME".into(), "/home/ada/.gemini".into())],
        cwd: "/home/ada/garden".into(),
        session_meta: Some(json!({"origin": "dango"})),
        resume: Some("s-9".into()),
        origin: ide_acp::portable::PortableOrigin::Installed {
            version: "0.9.0".into(),
            verified: true,
        },
        mcp_servers: vec![ide_acp::mcp::McpServerSpec {
            name: "github".into(),
            transport: ide_acp::mcp::McpTransport::Http,
            command: String::new(),
            args: Vec::new(),
            url: "https://api.example.com/mcp".into(),
            env: Vec::new(),
            headers: vec![("Authorization".into(), "Bearer x".into())],
            origin: ide_acp::mcp::McpOrigin::User,
            enabled: true,
        }],
        trusted: true,
        untrusted_preset: true,
    }
}

/// A sample of every command of the own agent.
#[cfg(feature = "own-agent")]
pub(crate) fn own_commands() -> Vec<(&'static str, ide_session::OwnCommand)> {
    use ide_session::OwnCommand;
    samples!(OwnCommand {
        "set_profile+own-agent": OwnCommand::SetProfile(_) => OwnCommand::SetProfile(ide_agent::Profile::Ask),
        "set_approval+own-agent": OwnCommand::SetApproval(_) => OwnCommand::SetApproval(ide_agent::Approval::All),
        "set_sandbox+own-agent": OwnCommand::SetSandbox(_) => OwnCommand::SetSandbox(false),
        "revoke_grants+own-agent": OwnCommand::RevokeGrants => OwnCommand::RevokeGrants,
        "policy+own-agent": OwnCommand::Policy => OwnCommand::Policy,
    })
}

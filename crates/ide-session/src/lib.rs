//! One driver over every agent session (docs/phase-13.md, B37a, E165), with or without a tab: it starts a session of
//! any of the four paths, sends prompts, answers requests by a rule it is handed, fans the session's events out to any number of views and ends every turn with a
//! typed result. It knows no AppKit; the app hands it the hop to the main thread. Each path's session implements
//! `ide_agent_core::AgentSession`, which the driver calls without asking which path it drives; a view reaches what
//! only some paths offer through neutral types of this crate, never through the session crates: a session's
//! [`Handle`], the overlays' [`manage`]ment, the [`agents`] a tab can run and [`prepare`] to start them, [`install`]
//! for those the app installs, the past sessions of a folder ([`history`]), the prompt that hands a conversation over to
//! another agent ([`handover`]) and the app's [`words`] for what the agents name only in English.
//!
//! # Starting
//!
//! A [`Launch`] names the [`AgentPath`] (Claude with its Remote Control and a rewind of the session it resumes,
//! Codex, OpenCode, an ACP preset found on the PATH, or, for the tests, the scripted session and a played recording
//! of Claude), the folder, the login shell's environment, model, effort, the session to resume, the user's
//! [`UserChoices`] and whether the workspace is trusted. [`Registry::start`] starts it under a [`SessionId`] the app
//! keeps in its context, with a [`RequestRule`], normally [`UserRule`].
//!
//! A workspace that is not trusted (E22) starts each path without the project's configuration, hooks and MCP
//! servers:
//!
//! | Path | Untrusted |
//! |---|---|
//! | Claude | `--setting-sources=user --strict-mcp-config` |
//! | Codex | the folder's `projects.<folder>.trust_level` set to `untrusted`, so no `.codex/` configuration loads |
//! | OpenCode | `OPENCODE_DISABLE_PROJECT_CONFIG` and `OPENCODE_DISABLE_CLAUDE_CODE` |
//! | ACP | no MCP servers handed over; OpenCode as above; every other agent is refused with [`LaunchError::Untrusted`] |
//!
//! # What only Dango builds (phase 15 G5)
//!
//! Three features, off by default, add what only Dango's app uses: `checkpoints` takes a checkpoint before each
//! prompt (I6, E34) with `Launch::git` and the prompt's unsaved buffers and hands it on in `Signal::Delivered`,
//! `Signal::CheckpointFinished` and `TurnEnd`; `orders` (with `checkpoints`) runs a session for a work order in its
//! bounds (`order`, E173), with `Launch::order`, `Launch::rule` and `OrderRule`; `own-agent` adds the app's own
//! agent (E6) as `AgentPath::Own` with `Driver::own` and `Signal::RuleAdded`.
//!
//! # Driving
//!
//! [`Driver::send`] queues a [`Prompt`]; it goes out when no turn runs. [`Driver::stop_turn`],
//! [`Driver::stop_background`], [`Driver::clear_queue`] and [`Driver::stop`] stop what they say;
//! an agent that does not follow [`Driver::stop_turn`] is ended by a further stop once a notice in the thread told of it,
//! and the next prompt starts it again. [`Driver::stop_task`] stops one subagent or background item and [`Driver::set_model`] switches the model where
//! the path can while it runs. Requests go to the rule once: [`Verdict::Allow`], [`Verdict::Deny`] with a reason the
//! agent reads where the path carries one, or [`Verdict::User`], after which the user answers through
//! [`Driver::answer_permission`], [`Driver::answer_questions`] and [`Driver::answer_plan`]. [`Driver::steer`] hands
//! a message to the turn that runs at once, [`Driver::answer_permission_as`] takes Claude's answer with an edited
//! input and suggestions to keep as rules, never one for destructive git, [`Driver::stop_turn`] also stops a turn
//! the agent began by itself, and [`Driver::handle`] hands out the session's [`Handle`] for what only some paths offer,
//! such as Claude Code's Remote Control and its usage. [`Driver::settings`], [`Driver::set_mode`] and
//! [`Driver::set_option`] reach the modes and settings of the other paths as an ACP agent's;
//! [`Driver::answer_option`] answers with any option a request offers, such as allowing for the whole session. A gap in OpenCode's stream holds neither prompts nor the end of a turn: the session goes on and is
//! reconciled once the stream is back.
//!
//! A view reaches the same operations as data: [`Driver::apply`] runs a [`Command`] and answers with a [`Reply`], which
//! the server of phase 22 will carry across its socket (E291); what hands out objects of this process, such as the
//! [`Handle`], stays a call on the driver.
//!
//! # Events
//!
//! Sessions report on their own threads into the driver's inbox, which asks [`Wake`] once for a hop to the main
//! thread; there the app calls [`Registry::flush`]. Each subscriber ([`Driver::subscribe`]) has a feed: control
//! events ([`Signal`]) complete and in order, invalidations coalesced, a redraw from the snapshot after a backlog of
//! more than 4096; a new subscriber's first [`Batch`] is the snapshot. `flush` returns the subscribers whose feed
//! just filled, which [`Driver::take`] empties; [`Driver::unsubscribe`] ends a feed. Once nobody follows a session,
//! the next flush stops it and the registry lets it go.
//!
//! [`Signal::Delivered`] says that a prompt went out, with the agent's id of the message, which rewinding names.
//! Going out is no acceptance: [`Driver::acceptance`] tells once the agent itself showed that it took a prompt, and
//! [`Driver::gate_prompts`] has a caller note each one durably right before it goes (E474).
//! [`Signal::Failed`] carries a path's failure in its words and
//! as a [`FailureKind`], such as a missing sign-in; [`Signal::RemoteControl`] tells that the agent's Remote Control
//! status changed, and [`Signal::SignIn`] how a sign-in the app started ended, to the agent's account or to an MCP
//! server.
//!
//! Every turn ends with [`Signal::TurnEnded`]: its [`TurnId`], an [`Outcome`] (succeeded, failed with the path's
//! words, cancelled, connection lost) and how much work still runs. Every path ends a turn in `Idle`, failed ones
//! too; the outcome comes from the last typed notice of an interruption, a stop of the agent's server or an error in
//! the turn that no output of the agent follows, and from the process's end.
//!
//! When OpenCode's event stream breaks off, [`Signal::StreamGap`] follows; once it is back, the driver reads
//! messages, waiting requests and usage from the server again ([`Signal::Resynced`]), or, when that fails, reports
//! [`Signal::NeedsPause`], after which [`Driver::resync`] tries again.
//!
//! The scripted session (feature `selftest`) plays a [`Script`] per prompt, writes files in the folder and asks for
//! permissions, so self-tests can run without an agent's CLI. A played recording of Claude (`AgentPath::Replay`)
//! takes no prompts; `Driver::feed` plays lines into it and hands what changed to the subscribers at once, and
//! `Driver::replay_plan` answers its plans.

#![forbid(unsafe_code)]

pub mod accounts;
pub mod agents;
mod backend;
#[cfg(feature = "checkpoints")]
mod checkpoint;
pub mod choices;
mod command;
mod driver;
mod feed;
pub mod freedom;
mod handle;
pub mod handover;
pub mod history;
mod id;
mod inbox;
pub mod install;
mod installs;
pub mod launch;
pub mod limit;
pub mod manage;
mod mirror;
pub mod modes;
mod offer;
#[cfg(feature = "orders")]
pub mod order;
mod overlay;
#[cfg(feature = "own-agent")]
mod own_agent;
pub mod path;
pub mod prepare;
mod reading;
mod recorded;
mod registry;
pub mod rule;
#[cfg(any(test, feature = "selftest"))]
pub mod script;
mod serving;
#[cfg(feature = "selftest")]
pub mod stand_in;
mod start;
mod tool_server;
pub mod turn;
#[cfg(feature = "orders")]
pub mod turns;
pub mod words;

pub use command::{Command, Reply};
pub use driver::{
    AnswerError, Delivery, Driver, Gate, PermissionReply, Prompt, SendError, StreamState, TrustGate, Wait,
};
pub use feed::{Batch, Delta, FeedMark, Marked, Signal};
pub use freedom::Freedom;
pub use handle::{Handle, HandleCall, HandleLink, HandleReply, no_session_to_sign_in};
pub use id::{SessionId, SubscriberId, TurnId};
pub use ide_agent_core::{
    Acceptance, AgentSession, Choice, FailureKind, Pairing, PermissionAnswer, PlanAnswer, RemoteControl, UsageWindow,
};
pub use inbox::Wake;
pub use launch::{AgentPath, Launch, LaunchError, PickedModel, PortableLaunch, PortablePath, UserChoices};
pub use mirror::{Gap, Mirror};
pub use offer::{ModelChoice, Offer};
#[cfg(feature = "orders")]
pub use order::{Order, OrderRule, Role};
#[cfg(feature = "own-agent")]
pub use own_agent::OwnCommand;
pub use path::{PathKind, PathTraits};
pub use reading::{FeedAsk, FeedsRead, Offered, OpenedFeed, SessionState};
pub use registry::Registry;
pub use rule::{Request, RequestKind, RequestRule, UserRule, Verdict};
#[cfg(any(test, feature = "selftest"))]
pub use script::{End, Script, ScriptTurn, Step};
pub use tool_server::ToolServer;
pub use turn::{Outcome, TurnEnd};

/// The login shell's environment as the app knows it, waiting up to the given time for it; empty while it is not
/// known.
pub type Environment = fn(std::time::Duration) -> Vec<(String, String)>;

//! The Leitstand's orchestrator (docs/phase-13.md, E160): work orders that agents build and check in worktrees of
//! their own. The crate is a functional core without AppKit, threads, an async runtime, file or process I/O or clock
//! reads: the app hands it what happened and carries out what it asks for on its lanes, so every rule is testable with
//! a set clock and scripted sessions.
//!
//! - [`Factory`] holds the orders of one project folder. [`Factory::handle`] takes an [`Input`] (a user command, a
//!   session event mapped into [`SessionEvent`], an effect's result, sleep and wake, [`InputKind::Tick`]) with its
//!   [`Stamp`] (monotonic milliseconds for limits, wall clock for display) and returns a [`Step`]: [`log`] entries
//!   first, then [`Effect`]s, then refused commands. The app appends `step.log` to each order's JSON-lines file
//!   before it runs any effect of that order, and only where the entries continue the file's last one; once they are
//!   on disk it tells [`Factory::logged`], and if the write fails it reports [`InputKind::LogFailed`], runs none of
//!   the order's effects, and the order goes back to what its log says (E167). [`Factory::restore`] rebuilds the
//!   factory from the log texts after a restart: running orders come back paused with "app ended", and operations
//!   begun without their end come back as [`Effect::Verify`].
//! - [`order::Order`] is an order's state, nothing but its [`event::Event`]s applied in turn; only the factory changes
//!   its station ([`Station`]) and condition ([`Condition`]), and a station is done when its gate passes (E166).
//! - [`limits`] holds the limits and the stall rule (E168), [`budget`] the budgets in three units and the daily account
//!   the app keeps across projects, [`quota`] the quotas per account, service and window (C65).
//! - [`models`] names the models and efforts an entry can take, from what the CLIs keep on the Mac.
//! - [`routing`] picks the entry of a role's ranked list (E162, E170) with vendors by model (E171) and what each path
//!   may do in orders ([`routing::Capabilities`], E173).
//! - [`workflow`] reads and edits `.dango/factory.toml` (E161) and merges it with the user's defaults
//!   ([`workflow::UserDefaults`], E183) into [`workflow::rules::Rules`], which only tighten and apply loosenings and
//!   gate commands only with the confirmations the app stores (E190).
//! - [`intake`] takes orders from issues (E176): the frozen origin, the task list as suggested criteria, and which
//!   issues automatic intake takes; such orders wait for G1 unless a single agent carries out an issue a maintainer
//!   released ([`release`], E600), and their text goes into prompts as foreign text.
//! - [`publish`] brings an accepted order to GitHub or GitLab on the user's click only ([`InputKind::Publish`], E177):
//!   the outgoing text scanned for secrets first, then push, merge request and the issue's comment as operations a
//!   restart verifies by the branch's head and the order's marker on the service.
//! - [`contract`] reads the builder's confirmation of or objection to the criteria in its first turn (E178).
//! - [`relevance`] classifies a diff's paths (E172), [`gates`] judges the review row (E163), [`verdict`] reads the
//!   reviewer's structured answer (E179), [`evidence`] binds the evidence to its fingerprint with the deviations
//!   first, [`options`] checks the sheet "Neuer Auftrag" (E185), [`prompt`] renders the templates.
//! - [`split`] reads the planner's questions before the specification (E221) and its split of a large order into
//!   sub-orders (E222), which G1 edits and approves; sub-orders are ordinary orders that start once their
//!   predecessors are taken over and share their parent's budget.
//! - [`panel`] is what the panel, the Leitstand tab's station strip and table, and the fleet line show (E175, E98);
//!   [`metrics`] the figures per role, agent and model (E180), which routing's tie-break reads once the app hands them in
//!   ([`InputKind::Metrics`]); [`learning`] the recurring findings a scout turns into a rule proposal (B47), and
//!   [`workflow::recurring`] the cleanup orders the workflow file repeats.
//! - [`reports`] keeps the Markdown files an order's path scope names in the project folder after its take-over, until
//!   the user deletes the done order ([`InputKind::Delete`]); [`order_files`] the drafts, attachments and setup files
//!   the app keeps for orders outside their worktrees (E219).
//!
//! Errors and reasons are typed values with the data a sentence in the user's language needs (E141); the app words
//! them, those of a failed step from its [`fault::Fault`] in the log (E519).
//!
//! The layers, each naming only those before it: roles, ids, stations and the other plain values; [`routing`],
//! [`evidence`], [`services`] and the user's choices for an order; [`event`] and [`prompt`]; [`workflow`], then [`options`],
//! [`intake`] and [`effect`]; [`log`], [`order`] and [`metrics`]; the factory that handles inputs, and [`panel`].
//!
//! ```
//! use ide_factory::workflow::rules::Rules;
//! use ide_factory::{Factory, Input, InputKind, Stage, Stamp};
//!
//! let mut factory = Factory::new(Stage::One, Rules::default());
//! let step = factory.handle(Input::new(Stamp::new(0, 0), InputKind::Tick));
//! assert!(step.log.is_empty() && step.effects.is_empty());
//! ```

#![forbid(unsafe_code)]

pub mod budget;
pub mod checks;
mod choices;
pub mod contract;
pub mod criteria;
pub mod effect;
pub mod event;
pub mod evidence;
mod factory;
pub mod fault;
pub mod gates;
mod hash;
pub mod ids;
pub mod input;
pub mod intake;
mod issue_origin;
pub mod learning;
pub mod limits;
pub mod log;
pub mod metrics;
pub mod models;
pub mod options;
pub mod order;
pub mod order_files;
mod pairs;
pub mod panel;
pub mod prompt;
pub mod publish;
pub mod quota;
mod rate;
pub mod release;
pub mod relevance;
pub mod reports;
mod role;
pub mod routing;
pub mod services;
mod services_check;
pub mod spec;
pub mod split;
pub mod station;
pub mod time;
pub mod verdict;
pub mod workflow;
mod worktree_location;

pub use effect::Effect;
pub use factory::{Factory, Families, Refusal, Refused, Regime, RestoreProblem, Restored, Step, Supply, UnreadFile};
pub use ids::{
    BranchName, CheckpointThreadName, CommitHash, Fingerprint, FrozenDir, HunkId, Marker, OPERATION_TRAILER,
    OperationId, OrderId, PromptId, RequestId, ResumeId, Revision, RulesHash, RunId, SessionKey, StartId, TreeHash,
    WorktreePath,
};
pub use input::{Input, InputKind, SessionEvent};
pub use order::Order;
pub use station::{
    Asked, Condition, FailReason, PauseReason, PredecessorStop, RiskClass, Role, Stage, Station, TakeOverBlocker,
    WaitReason,
};
pub use time::{Millis, Stamp};

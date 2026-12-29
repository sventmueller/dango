//! The Leitstand's runtime (docs/phase-13.md, B37a–B45a): one `ide_factory::Factory` per trusted project folder,
//! held by the app context, since orders belong to the folder and not to a window (E166). Every event becomes an
//! `Input` with both clocks; the step's log entries go to each order's log on the disk lane before any of its effects
//! run (E167), and the effects run on the app's lanes, their results coming back to the main thread by id (E142,
//! E143). Sessions run through one `ide_session::Registry` (E165). The Leitstand's views read and command it through the
//! functions in `api`, and show what `model` makes of it. The app is reached through its [`Host`] and [`Services`]
//! (E99).

mod accounts;
mod api;
mod arrivals;
mod clean_output;
mod clock;
mod day;
mod day_keeping;
mod delivery;
mod desk;
mod desks;
mod diff_reads;
mod diffs;
pub mod direct;
mod drafts;
mod effects;
mod environment;
mod environment_jobs;
mod forge;
mod freeze;
mod gates;
mod git;
mod host;
mod inbox;
mod intake;
mod issue_orders;
mod issue_reads;
mod job;
mod lanes;
mod launching;
mod learned;
mod learning;
mod lifecycle;
mod limited_orders;
mod listeners;
mod main_thread;
mod manifest;
pub mod models;
mod not_run;
mod notices;
mod now;
mod open_desk;
mod owed;
mod own_agent;
mod pace;
mod power;
#[cfg(feature = "selftest")]
pub mod probe;
mod publish;
mod releases;
mod reply;
mod retry;
mod rules;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod session_account;
mod session_links;
mod session_start;
mod sessions;
mod setups;
mod shared;
mod siblings;
mod space;
mod state;
mod steps;
mod store;
mod test_services;
mod threads;
mod trial;
mod wake_lock;
pub mod wire;
mod worktree_setup;

pub use api::Command;
pub use diff_reads::review_files;
pub use drafts::{discard_draft, draft_context, draft_id, drafts, keep_file, save_draft, start_draft};
pub use host::{ForgeHost, LoginHost, OwnAgentHost, Services, SleepHost, TrustHost, ViewsHost, WindowsHost};
pub use ide_leitstand_model as model;
pub use lifecycle::QuitWrite;
pub use limited_orders::{LimitedHost, LimitedOrder, nowhere};
pub use listeners::ListenerId;
pub use main_thread::{MainBound, MainThread};
pub use rules::DEFAULTS;
pub use sessions::{Found, SessionAccess};
pub use state::{Back, Host, Leitstand};
pub use trial::{choose_setup, confirm_setup, setup, try_setup};
pub use worktree_setup::WorktreeSetup;

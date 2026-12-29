//! The agent tab: one Claude, Codex, OpenCode or ACP session per tab in the base path of its workspace, with its
//! timeline, composer and status, as the official Claude Code extension shows it, drawn natively; Dango's Agents
//! panel, and behind the feature `own-agent` Dango's own agent (E6). The crate knows a workspace only by its id
//! (`ide_ui_common::workspace_host::Workspace`) and reaches the app's terminals, editors, the files of the base path,
//! trust and notifications through its `Host`.
//!
//! Every tab runs its session in an `ide_session::Registry`: the app's, which [`State::install_sessions`] hands over
//! as the app starts, else one the crate keeps, which starts its processes through
//! `ide_process::Supervisor::global()` and flushes on the main thread through `main_soon`. The self-test plays
//! recordings there through `ide_session::stand_in::replay_path` instead. [`attach`] opens a tab on a session of the
//! registry it did not start, such as a work order's (E184); the app feeds those tabs with [`session_fed`] after each
//! flush. [`plan::spec_view`] shows a specification without a session (E178).
//!
//! # Opening
//!
//! [`open_agent`] opens a tab with a new session of an [`Agent`] in the base path of a workspace, or with the past
//! session a [`Resume`] names; [`agents`] lists what the "new agent" menu offers. As a workspace comes back,
//! [`past_session`] finds the session a [`KeptSession`] names, on a worker, and [`restore_agent`] opens its tab again, the
//! conversation parked until the tab comes to the front.
//!
//! [`hand_over`] has another agent go on with a tab's thread in a tab of its own (E584).
//!
//! # Status
//!
//! Each tab shows its [`AgentStatus`] on its tab and in the workspace's row of the sidebar through
//! `TabDecor::set_tab_status`; [`AgentTab::agent_status`] reads it, [`running`] names the tabs that work, as quitting asks.
//! A turn that ends while the user looks elsewhere posts a notification through `SessionEventsHost::post_notice` and
//! shows `Attention` until the tab comes to the front.
//!
//! # Layers
//!
//! The modules use each other without a cycle, each only those named before it:
//!
//! - what knows no tab: identity and look (`key`, `look`), records and lists (`thread_records`, `offered`, `usage`),
//!   the views (`timeline`, `composer`, `header`, `panel`, `dialog`, `turn_bar`, `output_tab`, `plan_docs`), of which
//!   those that need their tab reach it through a small trait they define, and what a part keeps (`parts`);
//! - `state`: what the app keeps of the tabs, generic over the tab;
//! - `tab`: [`AgentTab`], made of those parts, and what it tells of itself;
//! - `host` and `tabs`: the app, and the open tabs in it;
//! - what a tab does, such as `sending`, `handover`, `requests`, `own`, `dialogs`, `menus`, `tab_session`, `feed`, `commands` and
//!   `submit`. Much of it are methods of the tab or its parts, which one part calls on another through the tab; such
//!   calls are no path, so the check for cycles does not see them;
//! - `target`, `root` and `dictated`: how AppKit and a dictation find a tab again;
//! - `opening`, which puts a tab together, then `workspace`, `actions`, `panel_actions` and `tab_driven`.

mod absorbing;
mod acp;
mod acp_install;
mod acp_start;
mod actions;
mod activity;
pub mod agent_panel;
mod agent_search;
mod attention;
mod card_links;
mod checkpoint;
mod choices;
mod claude_over_acp;
mod closing;
mod codex;
mod commands;
mod compose;
mod composer;
mod confirm;
mod context;
mod context_opening;
mod context_view;
mod dialog;
mod dialogs;
mod dictated;
mod environment;
mod feed;
mod handover;
mod header;
mod host;
mod installing;
mod key;
mod launch_out;
mod leave;
mod led;
mod limit_note;
mod limits;
mod look;
mod measures;
pub mod memory;
mod menus;
mod notify;
mod offered;
mod opening;
mod output_tab;
mod overlay;
#[cfg(feature = "own-agent")]
mod own;
mod owner;
mod page_selections;
mod panel;
mod panel_actions;
mod parts;
pub mod plan;
mod plan_docs;
mod plan_plus;
mod popup;
#[cfg(feature = "selftest")]
pub mod probe;
mod refreshing;
mod registry;
mod reply;
mod requests;
mod rewind;
mod rewind_actions;
mod root;
mod sending;
mod state;
mod status;
mod steer;
mod submit;
mod tab;
mod tab_driven;
mod tab_menu;
mod tab_parking;
mod tab_ref;
mod tab_session;
mod tab_shell;
mod tab_trust;
mod tabs;
mod target;
mod thread_records;
mod timeline;
mod trust_note;
#[cfg(feature = "checkpoints")]
mod turn_bar;
mod usage;
mod usage_asking;
mod waiting;
mod workspace;

use ide_ui_agent_cards::{cards, row, text};
use ide_ui_agent_composer::{field, mention, suggest};
use ide_ui_agent_kit::{figures, format, in_view, links, markdown, outside, rescale, stop, text_size, ui};
use ide_ui_agent_model::{driven, flow, model, news, refresh, remote_transcript, source, task_output};

pub use acp_install::{confirm_install, fetch_register, install_plan, progress_text};
pub use activity::{activity_count, activity_section};
pub use agent_panel::{PastSession, past_session, past_session_in_time, wait_for_writes};
pub use agent_search::{
    agents, agents_changed, agents_found, claude_program, installed, installed_presets, preset_menu, preset_menu_agents,
};
pub use cards::request::scope_name;
pub use cards::{notice_text, window_name};
#[cfg(feature = "checkpoints")]
pub use checkpoint::{checkpoints_of, restore_checkpoint, with_checkpoints};
pub use closing::{quit, workspace_closed};
pub use compose::{LastWrites, keep_for_next_start};
pub use dialogs::remove_claude_rule;
pub use driven::{Attach, Link, Rested, Sessions, Sleeper, Then, Unreached, Unsent, mismatch};
pub use feed::{retry_unclear, session_changed, session_fed, session_link_changed, session_resynced};
pub use format::{age, elapsed, percent, tokens};
pub(crate) use format::{short_age, time_of_day};
pub use host::LimitReached;
pub use host::{
    AgentChoice, CheckpointsHost, ChoicesHost, Host, Made, OwnAgentHost, PassedOn, SessionEventsHost, StateHost,
    TrustPolicyHost, ViewsHost, host, state,
};
pub use ide_session::agents::{AcpAgent, Agent, agent_name, set_offer};
pub use ide_ui_agent_composer::{ComposeField, ComposerOwner, ComposerSetup};
pub use ide_ui_agent_composer::{ContextHost, DictatedField, Dictation, DictationHost, Hit};
pub use ide_ui_agent_kit::style;
pub use ide_ui_agent_model::work;
#[cfg(feature = "own-agent")]
pub use ide_ui_agent_own as own_agent;
pub use ide_ui_common::workspace_host::AgentStatus;
pub use installing::install;
pub use key::{AgentKey, KeptSession};
pub use led::led_working;
pub use limits::about_switching;
pub use look::AgentLook;
pub use model::outbox::ASK_WITHIN;
#[cfg(feature = "own-agent")]
pub use opening::open_own;
pub use opening::{open_agent, open_agent_in, open_preset, open_tab, restore_agent};
pub use outside::{ci_log, terminal_block};
#[cfg(feature = "own-agent")]
pub use own::{fill_menu as fill_own_menu, menu_choice as own_menu_choice};
pub use reply::{PlanReply, Refused, Reply, declinable, hears_reasons};
pub use source::Resume;
pub use steer::{
    Setting, Settings, answer_questions, answer_request, answer_request_text, configure, decline_request, finished,
    hear_answer, modes, prompt_commands, sandboxed, send_remote_then, set_mode, settings,
};
pub use stop::Stop;
pub use tab::{AgentTab, State};
pub use tab_driven::attach;
pub use tab_parking::{
    server_tab_rests, server_tab_runs, session_needed, session_rested, session_rests, session_shown,
};
pub use tabs::{all, holds_prompts, of_workspace, running, running_in, working_in};
pub use text_size::{CHAT_FONT_MAX, CHAT_FONT_MIN, CHAT_FONT_SIZE, current as text_size, set_text_size};
pub use ui::{framed, icon, insets, separator};
pub use usage::Window as UsageWindowShare;
pub use usage_asking::{account_usage, ask_usage, learn_usage};
pub use workspace::{came_to_front, can_show_work, resume_in, show_pending, show_work, toggle_focus, trust_changed};

#[cfg(feature = "selftest")]
mod selftest_probe;

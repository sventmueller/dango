//! The overlays' management of a session another process runs (E291): each call crosses as a [`ManageCall`] inside a
//! `HandleCall`, the process that runs the session answers it with its own management of that session, and the
//! answer comes back as a [`ManageReply`].

pub(crate) mod blocked;
mod forward;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_core::json::{As, Keep, Maybe, Outcome, named_field};
use ide_thread::Thread;
use serde::{Deserialize, Serialize};

use super::model::{
    Account, App, Aside, AutoMemory, Behavior, Blocked, Exported, Feature, Features, FeedbackKind, Goal, GoalStatus,
    Hook, HookDraft, Hooks, MarketChange, McpCaps, McpDraft, McpServer, Memory, PermissionCaps, PermissionRule,
    Permissions, PluginCaps, PluginChange, PluginStep, Plugins, ReviewTarget, Scope, Settings, Skill, StatusSection,
    Styles,
};
use super::{Done, Manage, Unavailable, claude, codex, opencode};
use crate::handle::{Handle, Inner, Offer, Remote};

/// What of the tab's place the process that runs the session cannot know itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceSpec {
    #[serde(rename = "folder", alias = "cwd")]
    pub cwd: PathBuf,
    /// Claude's output style in effect and the ones to choose from, as the tab last learned them.
    #[serde(default, with = "As::<Maybe<Styles>>")]
    pub styles: Option<(String, Vec<String>)>,
}

/// What a management lets the user change, asked once per management.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    #[serde(with = "blocked")]
    pub feedback_sends: Blocked,
    pub mcp_caps: McpCaps,
    pub permission_caps: PermissionCaps,
    #[serde(with = "blocked")]
    pub hooks_blocked: Blocked,
    #[serde(with = "blocked")]
    pub skills_blocked: Blocked,
    pub plugin_caps: PluginCaps,
}

impl Facts {
    fn of(manage: &dyn Manage) -> Facts {
        Facts {
            feedback_sends: manage.feedback_sends(),
            mcp_caps: manage.mcp_caps(),
            permission_caps: manage.permission_caps(),
            hooks_blocked: manage.hooks_blocked(),
            skills_blocked: manage.skills_blocked(),
            plugin_caps: manage.plugin_caps(),
        }
    }
}

named_field!(of_name, name);
named_field!(of_source, source);
named_field!(of_style, style);
named_field!(switched, on);
named_field!(of_target, target);

/// A call of [`Manage`] as data, with its arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManageCall {
    Abilities,
    Status,
    Export,
    Plugins,
    PluginInstall {
        id: String,
        scope: Scope,
        update: bool,
        accept: Option<String>,
    },
    SetPlugin {
        id: String,
        scope: Scope,
        on: bool,
    },
    PluginRemove {
        id: String,
        scope: Scope,
    },
    /// Adds the marketplace at this source.
    MarketAdd(#[serde(with = "of_source")] String),
    /// Fetches the marketplace of that name again.
    MarketUpdate(#[serde(with = "of_name")] String),
    MarketRemove(#[serde(with = "of_name")] String),
    Account,
    SignOut,
    SendFeedback {
        kind: FeedbackKind,
        title: String,
        description: String,
    },
    SetSetting {
        #[serde(rename = "setting")]
        key: String,
        value: String,
    },
    Aside {
        question: String,
        before: Vec<Aside>,
    },
    McpServers,
    SetMcp {
        name: String,
        on: bool,
    },
    McpReconnect(#[serde(with = "of_name")] String),
    McpSignIn(#[serde(with = "of_name")] String),
    McpSignInAnswer {
        name: String,
        url: String,
    },
    McpSignOut(#[serde(with = "of_name")] String),
    McpAdd(McpDraft),
    McpRemove {
        name: String,
        scope: Scope,
    },
    Permissions,
    RuleAdd {
        rule: String,
        behavior: Behavior,
        scope: Scope,
    },
    RuleRemove(PermissionRule),
    Hooks,
    HookAdd(HookDraft),
    HookReplace {
        old: Hook,
        draft: HookDraft,
    },
    HookRemove(Hook),
    Memory,
    SetAutoMemory(#[serde(with = "switched")] bool),
    AutoMemory,
    MemoryReset,
    Settings,
    SetStyle(#[serde(with = "of_style")] String),
    Skills,
    SetSkill {
        skill: Skill,
        on: bool,
    },
    Goal,
    SetGoal {
        objective: Option<String>,
        status: Option<GoalStatus>,
    },
    ClearGoal,
    Review(#[serde(with = "of_target")] ReviewTarget),
    Apps,
    Features,
    SetFeature {
        feature: Feature,
        on: bool,
    },
}

/// An answer a [`ManageReply`] carries.
trait Carried: Sized + Send + 'static {
    fn wrap(answer: Result<Self, Explained>) -> ManageReply;
    fn unwrap(reply: ManageReply) -> Option<Result<Self, Explained>>;
}

macro_rules! replies {
    ($($variant:ident($answer:ty)),* $(,)?) => {
        /// What a [`ManageCall`] answers: its result, with what went wrong in the user's words.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum ManageReply {
            $($variant(#[serde(with = "As::<Outcome<Keep<_>, Keep<Explained>>>")] Result<$answer, Explained>),)*
        }

        $(impl Carried for $answer {
            fn wrap(answer: Result<Self, Explained>) -> ManageReply {
                ManageReply::$variant(answer)
            }

            fn unwrap(reply: ManageReply) -> Option<Result<Self, Explained>> {
                match reply {
                    ManageReply::$variant(answer) => Some(answer),
                    _ => None,
                }
            }
        })*
    };
}

replies! {
    Abilities(Box<Facts>),
    Status(Vec<StatusSection>),
    Exported(Exported),
    Plugins(Plugins),
    PluginStep(PluginStep),
    Done(()),
    Account(Account),
    Text(String),
    Aside(Aside),
    McpServers(Vec<McpServer>),
    Address(Option<String>),
    Permissions(Permissions),
    Hooks(Hooks),
    Memory(Memory),
    AutoMemory(Option<AutoMemory>),
    Settings(Settings),
    Skills(Vec<Skill>),
    Goal(Option<Goal>),
    Apps(Vec<App>),
    Features(Features),
}

/// `done` as the `Done` of a management, whose answer goes back as a reply.
fn back<T: Carried>(done: Box<dyn FnOnce(ManageReply) + Send>) -> Done<T> {
    Box::new(move |answer| done(T::wrap(answer)))
}

impl ManageCall {
    /// Whether it only reads.
    pub fn reads(&self) -> bool {
        matches!(
            self,
            ManageCall::Abilities
                | ManageCall::Status
                | ManageCall::Export
                | ManageCall::Plugins
                | ManageCall::Account
                | ManageCall::McpServers
                | ManageCall::Permissions
                | ManageCall::Hooks
                | ManageCall::Memory
                | ManageCall::AutoMemory
                | ManageCall::Settings
                | ManageCall::Skills
                | ManageCall::Goal
                | ManageCall::Apps
                | ManageCall::Features
        )
    }

    /// Runs the call on `manage`, in the process that runs the session, and hands the reply to `done`.
    pub fn run(self, manage: &dyn Manage, done: Box<dyn FnOnce(ManageReply) + Send>) {
        match self {
            ManageCall::Abilities => done(ManageReply::Abilities(Ok(Box::new(Facts::of(manage))))),
            ManageCall::Status => manage.status(back(done)),
            ManageCall::Export => manage.export(back(done)),
            ManageCall::Plugins => manage.plugins(back(done)),
            ManageCall::PluginInstall {
                id,
                scope,
                update,
                accept,
            } => manage.plugin_install(&id, scope, update, accept, back(done)),
            ManageCall::Account => manage.account(back(done)),
            ManageCall::SignOut => manage.sign_out(back(done)),
            ManageCall::SendFeedback {
                kind,
                title,
                description,
            } => manage.send_feedback(kind, &title, &description, back(done)),
            ManageCall::SetSetting { key, value } => manage.set_setting(&key, &value, back(done)),
            ManageCall::Aside { question, before } => manage.aside(&question, &before, back(done)),
            call => call.run_more(manage, done),
        }
    }

    fn run_more(self, manage: &dyn Manage, done: Box<dyn FnOnce(ManageReply) + Send>) {
        match self {
            ManageCall::McpServers => manage.mcp_servers(back(done)),
            ManageCall::SetMcp { name, on } => manage.mcp_toggle(&name, on, back(done)),
            ManageCall::McpReconnect(name) => manage.mcp_reconnect(&name, back(done)),
            ManageCall::McpSignIn(name) => manage.mcp_sign_in(&name, back(done)),
            ManageCall::McpSignInAnswer { name, url } => manage.mcp_sign_in_answer(&name, &url, back(done)),
            ManageCall::McpSignOut(name) => manage.mcp_sign_out(&name, back(done)),
            ManageCall::McpAdd(draft) => manage.mcp_add(draft, back(done)),
            ManageCall::McpRemove { name, scope } => manage.mcp_remove(&name, scope, back(done)),
            ManageCall::Permissions => manage.permissions(back(done)),
            ManageCall::RuleAdd { rule, behavior, scope } => manage.rule_add(&rule, behavior, scope, back(done)),
            ManageCall::RuleRemove(rule) => manage.rule_remove(&rule, back(done)),
            ManageCall::Hooks => manage.hooks(back(done)),
            ManageCall::HookAdd(draft) => manage.hook_add(draft, back(done)),
            ManageCall::HookReplace { old, draft } => manage.hook_replace(&old, draft, back(done)),
            ManageCall::HookRemove(hook) => manage.hook_remove(&hook, back(done)),
            call => call.run_rest(manage, done),
        }
    }

    fn run_rest(self, manage: &dyn Manage, done: Box<dyn FnOnce(ManageReply) + Send>) {
        match self {
            ManageCall::Memory => manage.memory(back(done)),
            ManageCall::SetAutoMemory(on) => manage.set_auto_memory(on, back(done)),
            ManageCall::AutoMemory => manage.auto_memory(back(done)),
            ManageCall::MemoryReset => manage.memory_reset(back(done)),
            ManageCall::Settings => manage.settings(back(done)),
            ManageCall::SetStyle(style) => manage.set_style(&style, back(done)),
            ManageCall::Skills => manage.skills(back(done)),
            ManageCall::SetSkill { skill, on } => manage.set_skill(&skill, on, back(done)),
            ManageCall::Goal => manage.goal(back(done)),
            ManageCall::SetGoal { objective, status } => manage.set_goal(objective.as_deref(), status, back(done)),
            ManageCall::ClearGoal => manage.clear_goal(back(done)),
            ManageCall::Review(target) => manage.review(target, back(done)),
            ManageCall::Apps => manage.apps(back(done)),
            ManageCall::Features => manage.features(back(done)),
            ManageCall::SetFeature { feature, on } => manage.set_feature(&feature, on, back(done)),
            call => call.run_plugins(manage, done),
        }
    }

    fn run_plugins(self, manage: &dyn Manage, done: Box<dyn FnOnce(ManageReply) + Send>) {
        match self {
            ManageCall::SetPlugin { id, scope, on } => {
                let change = if on {
                    PluginChange::Enable
                } else {
                    PluginChange::Disable
                };
                manage.plugin_change(&id, scope, change, back(done));
            }
            ManageCall::PluginRemove { id, scope } => {
                manage.plugin_change(&id, scope, PluginChange::Uninstall, back(done));
            }
            ManageCall::MarketAdd(source) => manage.market_change(&source, MarketChange::Add, back(done)),
            ManageCall::MarketUpdate(name) => manage.market_change(&name, MarketChange::Update, back(done)),
            ManageCall::MarketRemove(name) => manage.market_change(&name, MarketChange::Remove, back(done)),
            _ => done(ManageReply::Done(Err(super::unavailable()))),
        }
    }
}

/// The management of the session another process runs behind `remote`, for the tab at `place`.
pub(super) fn open(remote: Remote, place: &super::Place) -> Box<dyn Manage> {
    let place = PlaceSpec {
        cwd: place.cwd.clone(),
        styles: place.offer.as_ref().and_then(Offer::styles),
    };
    Box::new(forward::Forward::new(remote, place))
}

/// The management of the session behind `handle`, in the process that runs it, whose conversation is `thread`, whose
/// agent was started with `env` and, for an ACP agent, offers `caps`. An ACP agent's MCP servers are the app's, so
/// the client manages them itself (`acp_there`); this answers what needs the session.
pub(crate) fn serve(
    handle: &Handle,
    place: PlaceSpec,
    thread: Arc<Thread>,
    env: Vec<(String, String)>,
    caps: Option<ide_thread::Capabilities>,
) -> Box<dyn Manage> {
    match handle.inner() {
        Inner::Claude(session) => {
            let session = (!handle.is_ended()).then(|| session.clone());
            let environment: claude::Env = Arc::new(move |_| env.clone());
            Box::new(claude::Claude::new(session, place.cwd, place.styles, environment))
        }
        Inner::Codex(session) => Box::new(codex::Codex::new(session.clone(), thread, place.cwd)),
        Inner::OpenCode(session) => Box::new(opencode::OpenCode::new(session.clone(), thread, place.cwd)),
        Inner::Acp(session) => {
            let place = super::Place {
                agent: crate::agents::Agent::of_thread(thread.agent()),
                cwd: place.cwd,
                thread,
                trusted: false,
                caps,
                offer: None,
                environment: |_| Vec::new(),
                mcp: Arc::new(super::AppFile),
            };
            Box::new(super::acp::Acp::new(Some(session.clone()), place))
        }
        Inner::Remote(_) => Box::new(Unavailable),
    }
}

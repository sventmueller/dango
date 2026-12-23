//! The calls of the overlays' management and of the action commands as data, with what they answer (E291).

use std::path::PathBuf;

use ide_core::explain::Explained;
use ide_core::json::{As, Keep, Maybe, Outcome, named_field};
use serde::{Deserialize, Serialize};

use super::blocked;
use super::model::{
    Account, App, Aside, AutoMemory, Behavior, Blocked, Exported, Feature, Features, FeedbackKind, Goal, GoalStatus,
    Hook, HookDraft, Hooks, McpCaps, McpDraft, McpServer, Memory, PermissionCaps, PermissionRule, Permissions,
    PluginCaps, PluginStep, Plugins, ReviewTarget, Scope, Settings, Skill, StatusSection, Styles,
};

named_field!(of_name, name);
named_field!(of_source, source);
named_field!(of_style, style);
named_field!(switched, on);
named_field!(of_target, target);
named_field!(of_task, task);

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

/// A call of [`crate::manage::Manage`] as data, with its arguments.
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
}

/// An answer a [`ManageReply`] carries.
pub(crate) trait Carried: Sized + Send + 'static {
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

/// An action command for the process that runs the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActCall {
    Compact,
    Fork,
    Rename {
        title: String,
        /// The revision of the list of sessions the user saw; the client that has the list puts it in.
        revision: u64,
    },
    Archive,
    Delete,
    Init,
    Plan(#[serde(with = "of_task")] String),
}

/// What an action command did in the process that runs the session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acted {
    /// The agent's id of the conversation a fork goes on in.
    pub conversation: Option<String>,
    /// The fork's title.
    pub title: Option<String>,
    /// What it would have told the tab.
    pub notices: Vec<String>,
    /// The prompts it would have sent in the tab.
    pub prompts: Vec<String>,
}

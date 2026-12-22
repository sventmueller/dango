//! What the overlays show, the same for every agent: each path's management turns its protocol's answers into these,
//! and the overlays build their rows from nothing else.

use ide_core::json::{As, List, Maybe, NameValue, NamedChoice, NamedPath, named_fields};
use ide_core::unknown::{readable, readable_or_default, readable_value, reads_unknown_as};
use serde::{Deserialize, Deserializer, Serialize};

named_fields! {
    /// A row of a status section; one without a label is a sentence.
    StatusRow { label: Option<String>, value: String }
}

named_fields! {
    /// A setting that is on or off and whether the user may switch it.
    Switch { on: bool, switchable: bool }
}

named_fields! {
    /// The output style in effect and those to choose from.
    pub(crate) Styles { current: String, styles: Vec<String> }
}

/// A section of `/status`: its title and rows, each a name and a value; a row without a name is a sentence.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusSection {
    pub title: String,
    #[serde(with = "As::<List<StatusRow>>")]
    pub rows: Vec<(Option<String>, String)>,
}

/// A question asked beside the conversation and its answer (`/btw`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aside {
    pub question: String,
    pub answer: String,
    /// What to know about the answer, such as that another model gave it.
    pub note: Option<String>,
}

/// The conversation as text, for `/export`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exported {
    pub text: String,
    /// The file name to offer when saving it.
    pub file_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum McpState {
    /// Connected; its tools are offered.
    Connected,
    /// Connecting.
    Pending,
    /// It could not connect.
    Failed,
    /// It waits for a sign-in.
    NeedsSignIn,
    Disabled,
    /// The agent does not report it.
    Unknown,
}

reads_unknown_as!(McpState, |_| McpState::Unknown);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// A program on this Mac, talked to over its standard input and output.
    Stdio,
    /// A server on the web, over HTTP.
    Http,
    /// A server on the web, over server-sent events.
    Sse,
}

impl Transport {
    pub const ALL: [Transport; 3] = [Transport::Stdio, Transport::Http, Transport::Sse];

    /// The name the agents' configurations use.
    pub fn id(self) -> &'static str {
        match self {
            Transport::Stdio => "stdio",
            Transport::Http => "http",
            Transport::Sse => "sse",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// This project, for this user only.
    Local,
    /// This project, shared with everyone who has it (`.mcp.json`).
    Project,
    /// Every project of this user.
    User,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::Local, Scope::Project, Scope::User];

    /// The name the agents' configurations use.
    pub fn id(self) -> &'static str {
        match self {
            Scope::Local => "local",
            Scope::Project => "project",
            Scope::User => "user",
        }
    }

    pub fn from_id(id: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|scope| scope.id() == id)
    }
}

/// An MCP server as `/mcp` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    pub state: McpState,
    /// Why it failed, or what else the agent says about it.
    pub detail: Option<String>,
    /// How it is reached, as the agent names it.
    pub transport: Option<String>,
    /// Where its definition lives.
    #[serde(default, deserialize_with = "readable_or_default")]
    pub scope: Option<Scope>,
    /// How many tools it offers, while connected.
    pub tools: Option<usize>,
    /// Whether it can be signed in to: a server on the web.
    pub remote: bool,
}

/// Where the user connects a server that is a connector of their claude.ai account, which the CLI cannot sign in to.
const CONNECTORS: &str = "https://claude.ai/customize/connectors";

impl McpServer {
    /// The page the user connects the server on, where that is the only way to sign in to it.
    pub fn connected_on(&self) -> Option<&'static str> {
        (self.transport.as_deref() == Some("claudeai-proxy")).then_some(CONNECTORS)
    }
}

/// A new MCP server as the form describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpDraft {
    pub name: String,
    pub transport: Transport,
    /// The program and its arguments, for `Stdio`.
    pub command: Vec<String>,
    /// The address, for `Http` and `Sse`.
    pub url: String,
    /// Variables for the program, `NAME=value`.
    #[serde(with = "As::<List<NameValue>>")]
    pub env: Vec<(String, String)>,
    /// Headers for the server, `Name: value`.
    #[serde(with = "As::<List<NameValue>>")]
    pub headers: Vec<(String, String)>,
    pub scope: Scope,
}

/// Why an agent cannot do an action of an overlay; none when it can. The overlay shows the action greyed with it.
pub type Blocked = Option<&'static str>;

/// What `/mcp` can do for an agent; an action it cannot do shows greyed with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCaps {
    /// Why the states are not live, such as when they apply from the next session start.
    #[serde(with = "super::remote::blocked")]
    pub live: Blocked,
    #[serde(with = "super::remote::blocked")]
    pub toggle: Blocked,
    #[serde(with = "super::remote::blocked")]
    pub reconnect: Blocked,
    #[serde(with = "super::remote::blocked")]
    pub sign_in: Blocked,
    #[serde(with = "super::remote::blocked")]
    pub add: Blocked,
    #[serde(with = "super::remote::blocked")]
    pub remove: Blocked,
    /// Starting the session again, continuing its conversation, which servers that apply from the next start need.
    #[serde(with = "super::remote::blocked")]
    pub restart: Blocked,
    /// The transports a new server may use.
    #[serde(deserialize_with = "readable")]
    pub transports: Vec<Transport>,
    /// The places a new server may go.
    #[serde(deserialize_with = "readable")]
    pub scopes: Vec<Scope>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Behavior {
    Allow,
    Ask,
    Deny,
}

impl Behavior {
    pub const ALL: [Behavior; 3] = [Behavior::Allow, Behavior::Ask, Behavior::Deny];

    pub fn id(self) -> &'static str {
        match self {
            Behavior::Allow => "allow",
            Behavior::Ask => "ask",
            Behavior::Deny => "deny",
        }
    }

    pub fn from_id(id: &str) -> Option<Behavior> {
        Behavior::ALL.into_iter().find(|b| b.id() == id)
    }
}

/// A permission rule as `/permissions` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRule {
    pub behavior: Behavior,
    /// The rule, such as `Bash(git push *)`.
    pub rule: String,
    /// Where it lives, as the agent names it, which a removal takes back.
    pub source: String,
    /// Where it lives, for people.
    pub place: String,
    /// The agent's wording of what it allows.
    pub wording: Option<String>,
    /// Whether the user may remove it here.
    pub editable: bool,
}

/// The permission rules and the folders the agent may work in besides its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    #[serde(deserialize_with = "readable")]
    pub rules: Vec<PermissionRule>,
    pub folders: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionCaps {
    #[serde(with = "super::remote::blocked")]
    pub add: Blocked,
    #[serde(with = "super::remote::blocked")]
    pub remove: Blocked,
    /// The places a new rule may go.
    #[serde(deserialize_with = "readable")]
    pub scopes: Vec<Scope>,
}

/// A hook event the agent knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookEvent {
    pub name: String,
    pub summary: String,
    pub matcher: bool,
}

/// A hook as `/hooks` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hook {
    pub event: String,
    pub matcher: String,
    /// `command`, `prompt`, `http`, …
    pub kind: String,
    /// What runs.
    pub text: String,
    /// Where it lives, for people.
    pub place: String,
    /// Where it lives, as the agent names it.
    pub source: String,
    /// The definition as its file holds it, present for a hook the user may change.
    pub definition: Option<serde_json::Value>,
}

/// The hooks and the events they can run on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hooks {
    pub hooks: Vec<Hook>,
    pub events: Vec<HookEvent>,
    /// What the agent warns about its hooks, such as a file it could not read.
    pub notes: Vec<String>,
}

/// A new or changed hook as the form describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookDraft {
    pub event: String,
    pub matcher: String,
    pub command: String,
    pub timeout: Option<u64>,
    pub scope: Scope,
}

/// An instruction file the agent reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstructionFile {
    pub label: String,
    pub place: String,
    pub path: std::path::PathBuf,
    pub exists: bool,
}

/// The rows of `/memory`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub files: Vec<InstructionFile>,
    /// The folders it keeps memory in, by their label.
    #[serde(with = "As::<List<NamedPath>>")]
    pub folders: Vec<(String, std::path::PathBuf)>,
    /// Automatic memory: whether it is on and whether the user may switch it; none when the agent has none.
    #[serde(default, with = "As::<Maybe<Switch>>")]
    pub automatic: Option<(bool, bool)>,
}

/// Automatic memory as an agent that keeps it itself reports it, which `/memory` shows in place of
/// `Memory::automatic`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoMemory {
    pub on: bool,
    /// Why it cannot be switched here.
    #[serde(with = "super::remote::blocked")]
    pub blocked: Blocked,
    /// Where it stands, in the user's words.
    pub status: Option<String>,
    /// Why what it holds cannot be forgotten here.
    #[serde(with = "super::remote::blocked")]
    pub reset: Blocked,
}

/// A setting as `/config` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// The agent's name for it.
    pub key: String,
    pub label: String,
    pub value: String,
    /// Where its value comes from, for people.
    pub source: String,
    /// The values to choose from, by the agent's id and the name shown; none where it cannot be changed here.
    #[serde(with = "As::<List<NamedChoice>>")]
    pub choices: Vec<(String, String)>,
    /// The id of the value in use, among `choices`.
    pub current: String,
}

/// The rows of `/config`: the settings in effect, the output style and the files they live in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub settings: Vec<Setting>,
    /// The output style in effect and the ones to choose from; none when the agent has none.
    #[serde(default, with = "As::<Maybe<Styles>>")]
    pub styles: Option<(String, Vec<String>)>,
    /// Why the output style cannot be chosen here; with it the section shows greyed instead of missing.
    #[serde(with = "super::remote::blocked")]
    pub styles_blocked: Blocked,
    /// The settings files, by their label, to open in an editor.
    #[serde(with = "As::<List<NamedPath>>")]
    pub files: Vec<(String, std::path::PathBuf)>,
}

/// The output style section of `/config`: the styles to choose from, the one in use among them, and why none can be
/// chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleSection {
    pub styles: Vec<String>,
    /// The one in use, by its place in `styles`.
    pub current: Option<usize>,
    /// Why none can be chosen here.
    #[serde(with = "super::remote::blocked")]
    pub blocked: Blocked,
}

impl Settings {
    /// The output style section; none when the agent has no styles and does not say why.
    pub fn style_section(&self) -> Option<StyleSection> {
        match (&self.styles, self.styles_blocked) {
            (Some((current, styles)), blocked) => Some(StyleSection {
                styles: styles.clone(),
                current: styles.iter().position(|s| s == current),
                blocked,
            }),
            (None, Some(why)) => Some(StyleSection {
                styles: vec![splat_i18n::t("Standard").to_string()],
                current: Some(0),
                blocked: Some(why),
            }),
            (None, None) => None,
        }
    }
}

/// A skill as `/skills` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub shown: String,
    pub description: String,
    pub source: String,
    pub tokens: Option<u64>,
    pub enabled: bool,
    /// What the agent needs back to change it.
    pub handles: serde_json::Value,
}

/// A plugin, installed or offered by a marketplace (`/plugins`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugin {
    /// Its id, `name@marketplace`.
    pub id: String,
    pub name: String,
    pub marketplace: String,
    pub description: String,
    /// Its version, where known.
    pub version: Option<String>,
    /// Where it is installed; none for one only offered.
    pub scope: Option<Scope>,
    pub enabled: bool,
    /// How many installed it, as the marketplace counts.
    pub installs: Option<u64>,
    /// Why this plugin cannot take a newer version here; none when it can.
    #[serde(with = "super::remote::blocked")]
    pub update_blocked: Blocked,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marketplace {
    pub name: String,
    /// Where it comes from, such as a GitHub repository.
    pub source: String,
}

/// What `/plugins` shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plugins {
    #[serde(deserialize_with = "readable")]
    pub installed: Vec<Plugin>,
    /// The plugins the marketplaces offer.
    #[serde(deserialize_with = "readable")]
    pub available: Vec<Plugin>,
    pub marketplaces: Vec<Marketplace>,
}

/// What `/plugins` can do for an agent; an action it cannot do shows greyed with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCaps {
    /// The places a plugin may be installed, each greyed with its reason where it may not.
    #[serde(with = "super::remote::blocked::scoped")]
    pub scopes: Vec<(Scope, Blocked)>,
    /// Installing a plugin.
    #[serde(with = "super::remote::blocked")]
    pub install: Blocked,
    /// Switching a plugin on or off.
    #[serde(with = "super::remote::blocked")]
    pub toggle: Blocked,
    /// Updating a plugin.
    #[serde(with = "super::remote::blocked")]
    pub update: Blocked,
    /// Removing a plugin.
    #[serde(with = "super::remote::blocked")]
    pub remove: Blocked,
    /// Adding, fetching and removing marketplaces.
    #[serde(with = "super::remote::blocked")]
    pub markets: Blocked,
}

impl PluginCaps {
    /// Every action allowed, in every place.
    pub fn all() -> PluginCaps {
        PluginCaps {
            scopes: Scope::ALL.iter().map(|scope| (*scope, None)).collect(),
            install: None,
            toggle: None,
            update: None,
            remove: None,
            markets: None,
        }
    }
}

/// How an install or update ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum PluginStep {
    Done,
    /// It is done, and the overlay tells the user this.
    Note(String),
    /// It runs a command the marketplace declares, which the user has to see and accept first.
    Confirm {
        command: String,
        /// What accepting exactly this command takes.
        sha256: String,
    },
}

// The list read anew after `Done` shows whether it is there.
reads_unknown_as!(PluginStep, |_| PluginStep::Done);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginChange {
    Enable,
    Disable,
    /// Removes it.
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarketChange {
    /// Adds it from its source.
    Add,
    /// Fetches it again.
    Update,
    Remove,
}

/// Who is signed in to the agent (`/logout`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Whether anyone is signed in.
    pub signed_in: bool,
    /// How, in the user's words.
    pub method: String,
    /// The account's name or address, where the agent tells it.
    pub name: Option<String>,
}

/// What a report to the agent's maker is about (`/bug`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackKind {
    /// Something does not work.
    Bug,
    /// Something could be better.
    Idea,
}

impl FeedbackKind {
    pub const ALL: [FeedbackKind; 2] = [FeedbackKind::Bug, FeedbackKind::Idea];

    pub fn id(self) -> &'static str {
        match self {
            FeedbackKind::Bug => "bug",
            FeedbackKind::Idea => "idea",
        }
    }
}

/// How a goal stands (`/goal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// The agent works on it.
    Active,
    /// The user paused it.
    Paused,
    /// The agent cannot go on without the user.
    Blocked,
    /// The account's usage limit stopped it.
    UsageLimited,
    /// Its token budget is used up.
    BudgetLimited,
    /// It is reached.
    Complete,
}

/// Reads a status; a goal in one this version does not know is not reached. The enum itself stays closed, as a client
/// also sets one.
fn active_unless_known<'de, D: Deserializer<'de>>(deserializer: D) -> Result<GoalStatus, D::Error> {
    readable_value(deserializer).map(|status| status.unwrap_or(GoalStatus::Active))
}

/// A goal the agent works towards over several turns (`/goal`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    /// What the agent works towards.
    pub objective: String,
    #[serde(deserialize_with = "active_unless_known")]
    pub status: GoalStatus,
    /// How many tokens it may use; none without a limit.
    pub token_budget: Option<u64>,
    pub tokens_used: u64,
    /// How long the agent worked on it, in seconds.
    pub seconds_used: u64,
}

/// What `/review` looks at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewTarget {
    /// The changes not committed yet.
    Uncommitted,
    /// The changes against this branch.
    BaseBranch(String),
    Commit {
        sha: String,
        /// Its title, where known, which the review names.
        title: Option<String>,
    },
    /// What these instructions ask for.
    Custom(String),
}

/// An app or connector of the account (`/apps`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    pub name: String,
    pub description: String,
    /// Whether the account can reach it, such as after a sign-in.
    pub reachable: bool,
    pub enabled: bool,
}

/// A feature of the agent that can be switched (`/experimental`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feature {
    /// The agent's name for it.
    pub name: String,
    /// Its name for the user.
    pub shown: String,
    pub description: String,
    /// How far along it is, as the agent names it, such as `beta`.
    pub stage: String,
    pub enabled: bool,
    /// Why it cannot be switched here.
    #[serde(with = "super::remote::blocked")]
    pub blocked: Blocked,
}

/// What `/experimental` shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Features {
    pub features: Vec<Feature>,
    /// Whether a switch holds only until this session ends.
    pub session_only: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_style_section_shows_the_styles_with_the_one_in_use() {
        let settings = Settings {
            styles: Some(("Explanatory".into(), vec!["Default".into(), "Explanatory".into()])),
            ..Settings::default()
        };
        let section = settings.style_section().expect("a section");
        assert_eq!(section.current, Some(1));
        assert_eq!(section.blocked, None);
        assert_eq!(section.styles.len(), 2);
    }

    #[test]
    fn a_blocked_style_section_shows_greyed_with_its_reason_instead_of_missing() {
        let settings = Settings {
            styles_blocked: Some("no styles"),
            ..Settings::default()
        };
        let section = settings.style_section().expect("a greyed section");
        assert_eq!(section.blocked, Some("no styles"));
        assert_eq!(section.styles.len(), 1);
        assert_eq!(section.current, Some(0));
    }

    #[test]
    fn an_agent_without_styles_and_without_a_reason_has_no_style_section() {
        assert_eq!(Settings::default().style_section(), None);
    }

    #[test]
    fn every_plugin_action_is_allowed_in_every_place_when_all_are() {
        let caps = PluginCaps::all();
        assert_eq!(caps.scopes.len(), Scope::ALL.len());
        assert!(caps.scopes.iter().all(|(_, why)| why.is_none()));
        let blocked = [caps.install, caps.toggle, caps.update, caps.remove, caps.markets];
        assert!(blocked.iter().all(Option::is_none));
    }
}

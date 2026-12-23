//! The app's side of a remote management: every call goes to the process that runs the session and its answer
//! comes back to the overlay.

use std::sync::OnceLock;

use ide_core::explain::Explained;

use super::super::model::{
    Account, App, Aside, AutoMemory, Behavior, Blocked, Exported, Feature, Features, FeedbackKind, Goal, GoalStatus,
    Hook, HookDraft, Hooks, MarketChange, McpCaps, McpDraft, McpServer, Memory, PermissionCaps, PermissionRule,
    Permissions, PluginCaps, PluginChange, PluginStep, Plugins, ReviewTarget, Scope, Settings, Skill, StatusSection,
};
use super::super::{Done, Manage, Unavailable};
use super::facts_of;
use crate::handle::{HandleCall, HandleReply, Remote};
use crate::overlay::{Carried, Facts, ManageCall, PlaceSpec};

pub(super) struct Forward {
    remote: Remote,
    place: PlaceSpec,
    facts: OnceLock<Facts>,
    /// What stands in while the process that runs the session has not told its facts yet.
    unknown: OnceLock<Facts>,
}

impl Forward {
    pub(super) fn new(remote: Remote, place: PlaceSpec) -> Forward {
        Forward {
            remote,
            place,
            facts: OnceLock::new(),
            unknown: OnceLock::new(),
        }
    }

    fn handle_call(&self, call: ManageCall) -> HandleCall {
        HandleCall::Manage {
            place: self.place.clone(),
            call: Box::new(call),
        }
    }

    /// Sends `call` and waits for its answer; none once the session is gone.
    fn wait<T: Carried>(&self, call: ManageCall) -> Option<T> {
        read(self.remote.call(self.handle_call(call))).and_then(Result::ok)
    }

    fn ask<T: Carried>(&self, call: ManageCall, done: Done<T>) {
        self.remote.then(self.handle_call(call), read::<T>, move |answer| {
            done(answer.unwrap_or_else(|| Err(crate::words::gone())))
        });
    }

    /// The facts of the session's management; a link that answers later keeps none of a miss, so they are asked
    /// again until the answer came.
    fn facts(&self) -> &Facts {
        if let Some(facts) = self.facts.get() {
            return facts;
        }
        match self.wait::<Box<Facts>>(ManageCall::Abilities) {
            Some(facts) => self.facts.get_or_init(|| *facts),
            None => self.unknown.get_or_init(|| facts_of(&Unavailable)),
        }
    }
}

/// The answer `reply` carries; none where the session is gone or answered something else.
fn read<T: Carried>(reply: Option<HandleReply>) -> Option<Result<T, Explained>> {
    match reply {
        Some(HandleReply::Manage(reply)) => T::unwrap(reply),
        _ => None,
    }
}

impl Manage for Forward {
    fn live(&self) -> bool {
        let ended = self.remote.call(HandleCall::IsEnded);
        // Claude's management works from the start, the others' once their agent opened the conversation.
        ended == Some(HandleReply::Flag(false))
            && (self.remote.kind.traits().manages_unopened || self.remote.flag(HandleCall::IsReady))
    }

    fn status(&self, done: Done<Vec<StatusSection>>) {
        self.ask(ManageCall::Status, done);
    }

    fn export(&self, done: Done<Exported>) {
        self.ask(ManageCall::Export, done);
    }

    fn plugins(&self, done: Done<Plugins>) {
        self.ask(ManageCall::Plugins, done);
    }

    fn plugin_install(&self, id: &str, scope: Scope, update: bool, accept: Option<String>, done: Done<PluginStep>) {
        let id = id.to_string();
        self.ask(
            ManageCall::PluginInstall {
                id,
                scope,
                update,
                accept,
            },
            done,
        );
    }

    fn plugin_change(&self, id: &str, scope: Scope, change: PluginChange, done: Done<()>) {
        let id = id.to_string();
        let call = match change {
            PluginChange::Enable => ManageCall::SetPlugin { id, scope, on: true },
            PluginChange::Disable => ManageCall::SetPlugin { id, scope, on: false },
            PluginChange::Uninstall => ManageCall::PluginRemove { id, scope },
        };
        self.ask(call, done);
    }

    fn market_change(&self, name: &str, change: MarketChange, done: Done<()>) {
        let name = name.to_string();
        let call = match change {
            MarketChange::Add => ManageCall::MarketAdd(name),
            MarketChange::Update => ManageCall::MarketUpdate(name),
            MarketChange::Remove => ManageCall::MarketRemove(name),
        };
        self.ask(call, done);
    }

    fn account(&self, done: Done<Account>) {
        self.ask(ManageCall::Account, done);
    }

    fn sign_out(&self, done: Done<()>) {
        self.ask(ManageCall::SignOut, done);
    }

    fn feedback_sends(&self) -> Option<&'static str> {
        self.facts().feedback_sends
    }

    fn send_feedback(&self, kind: FeedbackKind, title: &str, description: &str, done: Done<String>) {
        let (title, description) = (title.to_string(), description.to_string());
        self.ask(
            ManageCall::SendFeedback {
                kind,
                title,
                description,
            },
            done,
        );
    }

    fn set_setting(&self, key: &str, value: &str, done: Done<()>) {
        let (key, value) = (key.to_string(), value.to_string());
        self.ask(ManageCall::SetSetting { key, value }, done);
    }

    fn aside(&self, question: &str, before: &[Aside], done: Done<Aside>) {
        let (question, before) = (question.to_string(), before.to_vec());
        self.ask(ManageCall::Aside { question, before }, done);
    }

    fn mcp_caps(&self) -> McpCaps {
        self.facts().mcp_caps.clone()
    }

    fn mcp_servers(&self, done: Done<Vec<McpServer>>) {
        self.ask(ManageCall::McpServers, done);
    }

    fn mcp_toggle(&self, name: &str, on: bool, done: Done<()>) {
        let name = name.to_string();
        self.ask(ManageCall::SetMcp { name, on }, done);
    }

    fn mcp_reconnect(&self, name: &str, done: Done<()>) {
        self.ask(ManageCall::McpReconnect(name.to_string()), done);
    }

    fn mcp_sign_in(&self, name: &str, done: Done<Option<String>>) {
        self.ask(ManageCall::McpSignIn(name.to_string()), done);
    }

    fn mcp_sign_in_answer(&self, name: &str, url: &str, done: Done<()>) {
        let (name, url) = (name.to_string(), url.to_string());
        self.ask(ManageCall::McpSignInAnswer { name, url }, done);
    }

    fn mcp_sign_out(&self, name: &str, done: Done<()>) {
        self.ask(ManageCall::McpSignOut(name.to_string()), done);
    }

    fn mcp_add(&self, draft: McpDraft, done: Done<()>) {
        self.ask(ManageCall::McpAdd(draft), done);
    }

    fn mcp_remove(&self, name: &str, scope: Scope, done: Done<()>) {
        let name = name.to_string();
        self.ask(ManageCall::McpRemove { name, scope }, done);
    }

    fn permission_caps(&self) -> PermissionCaps {
        self.facts().permission_caps.clone()
    }

    fn permissions(&self, done: Done<Permissions>) {
        self.ask(ManageCall::Permissions, done);
    }

    fn rule_add(&self, rule: &str, behavior: Behavior, scope: Scope, done: Done<()>) {
        let rule = rule.to_string();
        self.ask(ManageCall::RuleAdd { rule, behavior, scope }, done);
    }

    fn rule_remove(&self, rule: &PermissionRule, done: Done<()>) {
        self.ask(ManageCall::RuleRemove(rule.clone()), done);
    }

    fn hooks_blocked(&self) -> Blocked {
        self.facts().hooks_blocked
    }

    fn hooks(&self, done: Done<Hooks>) {
        self.ask(ManageCall::Hooks, done);
    }

    fn hook_add(&self, draft: HookDraft, done: Done<()>) {
        self.ask(ManageCall::HookAdd(draft), done);
    }

    fn hook_replace(&self, old: &Hook, draft: HookDraft, done: Done<()>) {
        let old = old.clone();
        self.ask(ManageCall::HookReplace { old, draft }, done);
    }

    fn hook_remove(&self, hook: &Hook, done: Done<()>) {
        self.ask(ManageCall::HookRemove(hook.clone()), done);
    }

    fn memory(&self, done: Done<Memory>) {
        self.ask(ManageCall::Memory, done);
    }

    fn set_auto_memory(&self, on: bool, done: Done<()>) {
        self.ask(ManageCall::SetAutoMemory(on), done);
    }

    fn auto_memory(&self, done: Done<Option<AutoMemory>>) {
        self.ask(ManageCall::AutoMemory, done);
    }

    fn memory_reset(&self, done: Done<()>) {
        self.ask(ManageCall::MemoryReset, done);
    }

    fn settings(&self, done: Done<Settings>) {
        self.ask(ManageCall::Settings, done);
    }

    fn set_style(&self, style: &str, done: Done<()>) {
        self.ask(ManageCall::SetStyle(style.to_string()), done);
    }

    fn skills(&self, done: Done<Vec<Skill>>) {
        self.ask(ManageCall::Skills, done);
    }

    fn skills_blocked(&self) -> Blocked {
        self.facts().skills_blocked
    }

    fn set_skill(&self, skill: &Skill, on: bool, done: Done<()>) {
        let skill = skill.clone();
        self.ask(ManageCall::SetSkill { skill, on }, done);
    }

    fn plugin_caps(&self) -> PluginCaps {
        self.facts().plugin_caps.clone()
    }

    fn goal(&self, done: Done<Option<Goal>>) {
        self.ask(ManageCall::Goal, done);
    }

    fn set_goal(&self, objective: Option<&str>, status: Option<GoalStatus>, done: Done<()>) {
        let objective = objective.map(str::to_string);
        self.ask(ManageCall::SetGoal { objective, status }, done);
    }

    fn clear_goal(&self, done: Done<()>) {
        self.ask(ManageCall::ClearGoal, done);
    }

    fn review(&self, target: ReviewTarget, done: Done<()>) {
        self.ask(ManageCall::Review(target), done);
    }

    fn apps(&self, done: Done<Vec<App>>) {
        self.ask(ManageCall::Apps, done);
    }

    fn features(&self, done: Done<Features>) {
        self.ask(ManageCall::Features, done);
    }

    fn set_feature(&self, feature: &Feature, on: bool, done: Done<()>) {
        let feature = feature.clone();
        self.ask(ManageCall::SetFeature { feature, on }, done);
    }
}

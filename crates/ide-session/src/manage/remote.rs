//! The overlays' management of a session another process runs (E291): each call crosses as a [`ManageCall`] inside a
//! `HandleCall`, the process that runs the session answers it with its own management of that session, and the
//! answer comes back as a [`ManageReply`].

mod forward;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use ide_thread::Thread;

use super::model::{MarketChange, PluginChange};
use super::{Done, Manage, Unavailable, claude, codex, opencode};
use crate::handle::{Handle, Remote};
use crate::offer::Offer;
use crate::overlay::{Carried, Facts, ManageCall, ManageReply, PlaceSpec};

fn facts_of(manage: &dyn Manage) -> Facts {
    Facts {
        feedback_sends: manage.feedback_sends(),
        mcp_caps: manage.mcp_caps(),
        permission_caps: manage.permission_caps(),
        hooks_blocked: manage.hooks_blocked(),
        skills_blocked: manage.skills_blocked(),
        plugin_caps: manage.plugin_caps(),
    }
}

/// `done` as the `Done` of a management, whose answer goes back as a reply.
fn back<T: Carried>(done: Box<dyn FnOnce(ManageReply) + Send>) -> Done<T> {
    Box::new(move |answer| done(T::wrap(answer)))
}

impl ManageCall {
    /// Runs the call on `manage`, in the process that runs the session, and hands the reply to `done`.
    pub fn run(self, manage: &dyn Manage, done: Box<dyn FnOnce(ManageReply) + Send>) {
        match self {
            ManageCall::Abilities => done(ManageReply::Abilities(Ok(Box::new(facts_of(manage))))),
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
/// the client manages them itself (`acp_proxy`); this answers what needs the session.
pub(crate) fn serve(
    handle: &Handle,
    place: PlaceSpec,
    thread: Arc<Thread>,
    env: Vec<(String, String)>,
    caps: Option<ide_thread::Capabilities>,
) -> Box<dyn Manage> {
    if let Some(session) = handle.local::<ide_claude::Session>() {
        let session = (!handle.is_ended()).then(|| session.clone());
        let environment: claude::Env = Arc::new(move |_| env.clone());
        return Box::new(claude::Claude::new(session, place.cwd, place.styles, environment));
    }
    if let Some(session) = handle.local::<ide_codex::Session>() {
        return Box::new(codex::Codex::new(session.clone(), thread, place.cwd));
    }
    if let Some(session) = handle.local::<ide_opencode::Session>() {
        return Box::new(opencode::OpenCode::new(session.clone(), thread, place.cwd));
    }
    let Some(session) = handle.local::<ide_acp::Session>() else {
        return Box::new(Unavailable);
    };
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

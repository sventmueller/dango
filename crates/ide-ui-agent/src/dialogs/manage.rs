//! The tab's side of the overlays' management, which `ide_session::manage` runs for every path (E146, E203): the
//! place it hands over, the tab the action commands act through, and the app's store of the MCP servers an ACP agent
//! gets, which keeps the user's own servers with their secret values in the store of secrets (R42).

use std::path::{Path, PathBuf};
use std::rc::Weak;
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_acp::mcp::McpServerSpec;
use ide_core::explain::Explained;
use ide_core::mcp_servers::{self, McpTransport, SWITCHED_OFF, StoredMcpServer, USER_SERVERS, secret_account};
use ide_core::settings::State;
use ide_session::manage::model::{Blocked, McpDraft, Scope, Transport};
use ide_session::manage::{ActionPlace, ActionTab, McpStore, Place};
pub(crate) use ide_session::manage::{Actions, Done, Manage};
use ide_thread::{ThreadId, UserMessage};
use ide_ui_common::workspace_host::{Notices, Trust};
use objc2::MainThreadMarker;
use serde_json::{Value, json};

use crate::acp::Agent;
use crate::tab::AgentTab;

/// The agent of `tab` as the session layer names it; `None` for the own agent, whose overlays are not built.
fn agent_of(tab: &AgentTab) -> Option<ide_session::agents::Agent> {
    match &tab.agent {
        Agent::Own => None,
        agent => Some(ide_session::agents::Agent::of_thread(agent.id())),
    }
}

/// The management of `tab`'s agent.
pub(crate) fn of(tab: &AgentTab) -> Box<dyn Manage> {
    let Some(agent) = agent_of(tab) else {
        return ide_session::manage::nothing();
    };
    let state = tab.state.borrow();
    let handle = state.source().handle();
    let place = Place {
        agent,
        cwd: tab.cwd.clone(),
        thread: state.thread().clone(),
        trusted: tab.controller().is_some_and(|controller| controller.is_trusted()),
        caps: state.acp_caps().cloned(),
        offer: state.source().offer(),
        environment: ide_ui_common::workspace_host::environment,
        mcp: Arc::new(Stored),
    };
    ide_session::manage::open(handle.as_ref(), place)
}

/// The action commands of `tab`'s agent (E203).
pub(crate) fn actions_of(tab: &AgentTab) -> Box<dyn Actions> {
    let Some(agent) = agent_of(tab) else {
        return ide_session::manage::actions(None, no_actions(tab));
    };
    let handle = tab.state.borrow().source().handle();
    let tab_handle: Weak<dyn ActionTab> = tab.me.borrow().clone();
    let place = ActionPlace {
        agent,
        tab: tab_handle,
        thread_id: tab.thread_id.clone(),
        cwd: tab.cwd.clone(),
        forget,
    };
    ide_session::manage::actions(handle.as_ref(), place)
}

/// The place of an agent without action commands.
fn no_actions(tab: &AgentTab) -> ActionPlace {
    let tab_handle: Weak<dyn ActionTab> = tab.me.borrow().clone();
    ActionPlace {
        agent: ide_session::agents::Agent::Claude,
        tab: tab_handle,
        thread_id: tab.thread_id.clone(),
        cwd: tab.cwd.clone(),
        forget,
    }
}

/// Forgets the conversation `id` in the Agents panel once its stored thread was archived or deleted.
fn forget(id: &ThreadId, archived: bool) {
    if archived {
        crate::agent_panel::set_archived(id, true);
    } else {
        crate::agent_panel::remove(id);
    }
}

impl ActionTab for AgentTab {
    fn dispatch(&self, message: UserMessage) {
        AgentTab::dispatch(self, message);
    }

    fn notice(&self, text: &str) {
        if let Some(controller) = self.controller() {
            controller.show_notice(text);
        }
    }
}

/// The MCP servers an ACP session in the folder `cwd` gets when it starts (E146), the project's only where it is
/// `trusted` (E22).
pub(crate) fn mcp_for_launch(cwd: &Path, env: &[(String, String)], trusted: bool) -> Vec<McpServerSpec> {
    ide_session::manage::acp_mcp::servers(&Stored, cwd, env, trusted)
}

/// Removes the allow rule `rule` Claude stored in `scope` of `project` through Claude's own writer, or straight from
/// the settings file where Claude Code is missing or too old for that writer (E146, E27); `done` runs on the main
/// thread.
pub fn remove_claude_rule(
    mtm: MainThreadMarker,
    project: PathBuf,
    scope: ide_claude::rules::Scope,
    rule: String,
    done: impl FnOnce(Result<(), Explained>) + 'static,
) {
    let bound = MainThreadBound::new(done, mtm);
    let back: Done<()> = Box::new(move |result| {
        ide_ui_common::util::main_soon(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                (bound.into_inner(mtm))(result);
            }
        });
    });
    let scope = match scope {
        ide_claude::rules::Scope::Local => Scope::Local,
        ide_claude::rules::Scope::Project => Scope::Project,
    };
    ide_session::manage::remove_allow_rule(project, scope, rule, ide_ui_common::workspace_host::environment, back);
}

/// The app's store of the MCP servers an ACP agent gets: the switched-off project servers and the user's own list in
/// the user's state, the secret values of the list in the store of secrets.
struct Stored;

impl McpStore for Stored {
    fn switched_off(&self) -> Vec<String> {
        State::load_user().get(&SWITCHED_OFF)
    }

    fn set_switched_off(&self, off: &[String]) -> Result<(), Explained> {
        State::load_user()
            .set(&SWITCHED_OFF, &off.to_vec())
            .map_err(|e| Explained::of(&e))
    }

    fn user_servers(&self) -> Vec<McpServerSpec> {
        let store = crate::own_agent::secrets();
        let users = State::load_user().get(&USER_SERVERS);
        (users.iter())
            .map(|stored| {
                let secrets = store
                    .get(&secret_account(&stored.name))
                    .ok()
                    .flatten()
                    .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                    .unwrap_or(Value::Null);
                handed(mcp_servers::user_server(stored, &secrets))
            })
            .collect()
    }

    fn toggle_user(&self, name: &str, enabled: bool) -> Option<Result<(), Explained>> {
        let mut state = State::load_user();
        let mut users = state.get(&USER_SERVERS);
        let user = users.iter_mut().find(|s| s.name == name)?;
        user.disabled = !enabled;
        Some(state.set(&USER_SERVERS, &users).map_err(|e| Explained::of(&e)))
    }

    fn adds(&self) -> Blocked {
        None
    }

    fn add(&self, draft: &McpDraft) -> Result<(), Explained> {
        let mut state = State::load_user();
        let mut users = state.get(&USER_SERVERS);
        if users.iter().any(|s| s.name == draft.name) {
            return Err(Explained(
                splat_i18n::t("Einen Server mit diesem Namen gibt es schon.").to_string(),
            ));
        }
        let (command, args) = draft
            .command
            .split_first()
            .map_or((String::new(), Vec::new()), |(c, a)| (c.clone(), a.to_vec()));
        let object = |pairs: &[(String, String)]| -> serde_json::Map<String, Value> {
            pairs.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))).collect()
        };
        let secrets = json!({ "env": object(&draft.env), "headers": object(&draft.headers) });
        crate::own_agent::secrets()
            .set(&secret_account(&draft.name), &secrets.to_string())
            .map_err(|e| Explained::of(&e))?;
        users.push(StoredMcpServer {
            name: draft.name.clone(),
            transport: Some(match draft.transport {
                Transport::Stdio => McpTransport::Stdio,
                Transport::Http => McpTransport::Http,
                Transport::Sse => McpTransport::Sse,
            }),
            command,
            args,
            url: draft.url.clone(),
            env: draft.env.iter().map(|(k, _)| k.clone()).collect(),
            headers: draft.headers.iter().map(|(k, _)| k.clone()).collect(),
            disabled: false,
        });
        state.set(&USER_SERVERS, &users).map_err(|e| Explained::of(&e))
    }

    fn remove(&self, name: &str) -> Result<(), Explained> {
        let mut state = State::load_user();
        let mut users = state.get(&USER_SERVERS);
        users.retain(|s| s.name != name);
        state.set(&USER_SERVERS, &users).map_err(|e| Explained::of(&e))?;
        crate::own_agent::secrets()
            .delete(&secret_account(name))
            .map_err(|e| Explained::of(&e))
    }
}

/// `server` of the user's state as the ACP session hands it over.
fn handed(server: mcp_servers::McpServerSpec) -> McpServerSpec {
    McpServerSpec {
        name: server.name,
        transport: match server.transport {
            McpTransport::Stdio => ide_acp::mcp::McpTransport::Stdio,
            McpTransport::Http => ide_acp::mcp::McpTransport::Http,
            McpTransport::Sse => ide_acp::mcp::McpTransport::Sse,
        },
        command: server.command,
        args: server.args,
        url: server.url,
        env: server.env,
        headers: server.headers,
        origin: match server.origin {
            mcp_servers::McpOrigin::Project => ide_acp::mcp::McpOrigin::Project,
            mcp_servers::McpOrigin::User => ide_acp::mcp::McpOrigin::User,
        },
        enabled: server.enabled,
    }
}

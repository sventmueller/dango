//! The app's side of the services its servers connect (docs/phase-42.md).

use std::path::PathBuf;
use std::time::Duration;

use ide_connectors::wire::Call;
use ide_core::explain::Explained;
use ide_core::main_thread::main_soon;
use ide_session::manage::acp_mcp::McpStore;
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_connectors::found::{self, Found, Source};
use ide_ui_connectors::{Answer, ConnectorsPage, Server, Then};
use ide_wire::Reply;
use ide_wire::capability::CONNECTORS;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::t;

use crate::agent_tab::AppMcpStore;
use crate::app_host::AppHost;
use crate::server_workspaces::Failure;
use crate::window::WindowController;

/// The server that keeps the marks of the threads of `window`, this Mac's as `Some(None)`; none on a machine whose
/// server the app does not know, where nothing connects a service.
fn keeper(window: &WindowController) -> Option<Option<String>> {
    let Some(remote) = crate::window::remote_of(window) else {
        return Some(None);
    };
    let key = remote.target().account();
    window.context().servers().target(&key).is_some().then_some(Some(key))
}

/// Tells the server of `workspace` that the second of `threads` takes over from the first, so that what is private there
/// stays so, and `then` whether it knows.
pub(crate) fn handed_over(
    host: &AppHost,
    workspace: WorkspaceId,
    (from, to): (&str, &str),
    then: ide_ui_agent::PassedOn,
) {
    let Some(window) = host.window(workspace) else {
        return then(Err(Explained(Failure::Unreachable.to_string())));
    };
    let Some(server) = keeper(&window) else {
        return then(Ok(()));
    };
    let cx = host.context();
    let client = match &server {
        Some(server) => cx.servers().client(server),
        None => cx.server().client(),
    };
    // An older server connects nothing, so nothing private stands in its threads.
    if client.is_some_and(|client| !client.can(CONNECTORS)) {
        return then(Ok(()));
    }
    let call = Call::Follow {
        from: from.to_owned(),
        to: to.to_owned(),
    };
    match ide_wire::Call::addon(CONNECTORS, &call) {
        Ok(call) => crate::server_workspaces::ask_on(&cx, server, call, |_, reply| then(followed(reply))),
        Err(why) => then(Err(Explained(why.to_string()))),
    }
}

/// Whether `reply` says that the server keeps the marks for the new thread.
fn followed(reply: Result<Reply, Failure>) -> Result<(), Explained> {
    match reply {
        Ok(Reply::Answer(Some(_))) => Ok(()),
        Ok(other) => Err(Explained(Failure::unexpected(&other).to_string())),
        Err(why) => Err(Explained(why.to_string())),
    }
}

/// How long a service may take to answer the server, which allows it two minutes.
const PATIENCE: Duration = Duration::from_secs(150);

/// What the server's `reply` says to a call that asked for `kind`.
fn answer(kind: Kind, reply: Result<Reply, Failure>) -> Result<Answer, Explained> {
    let said = |why: &dyn std::fmt::Display| Explained(why.to_string());
    let content = match reply {
        Ok(Reply::Answer(Some(content))) => content,
        Ok(other) => return Err(said(&Failure::unexpected(&other))),
        Err(why) => return Err(said(&why)),
    };
    let read = match kind {
        Kind::List => content.read().map(Answer::List),
        Kind::Step => content.read().map(Answer::Step),
        Kind::Connected => content.read().map(|looked| Answer::Connected(Box::new(looked))),
        Kind::Models => content.read().map(Answer::Models),
    };
    read.map_err(|why| said(&why))
}

/// What a call is answered with.
#[derive(Clone, Copy)]
enum Kind {
    List,
    Step,
    Connected,
    Models,
}

impl Kind {
    fn of(call: &Call) -> Kind {
        match call {
            Call::Connect { .. } | Call::Again { .. } | Call::Returned { .. } => Kind::Step,
            Call::Look { .. } => Kind::Connected,
            Call::Models {}
            | Call::SetModel { .. }
            | Call::RemoveModel { .. }
            | Call::CheckModel { .. }
            | Call::Agents {} => Kind::Models,
            _ => Kind::List,
        }
    }
}

/// What the agents on this Mac and the app's own list for ACP agents have set up.
fn found(store: &dyn McpStore) -> Vec<Found> {
    ide_core::main_guard::blocking("reading the agents' own MCP servers");
    let home = ide_core::paths::home();
    let environment = crate::environment::get().unwrap_or_default();
    let set = environment
        .iter()
        .find(|(name, value)| name == "CODEX_HOME" && !value.is_empty());
    let codex = set.map_or_else(|| home.join(".codex"), |(_, folder)| PathBuf::from(folder));
    let read = |file: PathBuf| match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                ide_core::diag::report("reading an agent's own MCP servers", error);
            }
            String::new()
        }
    };
    let own = store.user_servers();
    let mut found: Vec<Found> = own.iter().filter_map(found::of_acp).collect();
    found.extend(found::of_claude(&read(home.join(".claude.json"))));
    found.extend(found::of_codex(&read(codex.join("config.toml"))));
    found.retain(|found| !found.runs(ide_mcp::PROGRAM));
    found
}

impl ide_ui_connectors::Host for AppHost {
    fn servers(&self) -> Vec<Server> {
        let added = self.context().servers().sections().into_iter().map(|(key, ..)| Server {
            name: key.clone(),
            key: Some(key),
        });
        let own = Server {
            key: None,
            name: t("Dieser Mac").to_owned(),
        };
        std::iter::once(own).chain(added).collect()
    }

    fn refuses(&self, key: Option<&str>) -> Option<String> {
        let cx = self.context();
        let client = match key {
            Some(key) => cx.servers().client(key),
            None => cx.server().client(),
        };
        let older = client.is_some_and(|client| !client.can(CONNECTORS));
        older.then(|| t("Dieser Server ist zu alt für Konnektoren. Aktualisiere ihn.").to_owned())
    }

    fn ask(&self, key: Option<&str>, call: Call, then: Then) {
        let kind = Kind::of(&call);
        match ide_wire::Call::addon(CONNECTORS, &call) {
            Ok(call) => {
                let answered = move |_: &_, reply| then(answer(kind, reply));
                let server = key.map(str::to_owned);
                crate::server_workspaces::ask_patiently(&self.context(), server, call, PATIENCE, answered);
            }
            Err(why) => then(Err(Explained(why.to_string()))),
        }
    }

    fn projects(&self, key: Option<&str>) -> Vec<PathBuf> {
        let cx = self.context();
        let entries = match key {
            None => cx.server_workspaces().entries(),
            Some(key) => {
                let sections = cx.servers().sections().into_iter();
                let mut sections = sections.filter(|(server, ..)| server == key);
                sections.next().map(|(_, _, entries)| entries).unwrap_or_default()
            }
        };
        (entries.into_iter())
            .filter(|entry| entry.trusted)
            .map(|entry| entry.folder)
            .collect()
    }

    fn find(&self, then: Box<dyn FnOnce(Vec<Found>)>) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let then = dispatch2::MainThreadBound::new(then, mtm);
        crate::server_link::off_main(move || {
            let found = found(&AppMcpStore);
            main_soon(move || {
                if let Some(mtm) = MainThreadMarker::new() {
                    then.into_inner(mtm)(found);
                }
            });
        });
    }

    fn adopted(&self, found: &Found) {
        // Claude's and Codex's files are the user's own, which the app leaves as they are.
        if found.source == Source::Acp
            && let Err(why) = AppMcpStore.remove(&found.name)
        {
            ide_core::diag::report("taking a server off the app's own list", why);
        }
    }
}

struct Page(Retained<ConnectorsPage>);

impl ide_ui_settings::OutsidePage for Page {
    fn view(&self) -> Retained<NSView> {
        self.0.view()
    }

    fn show_server(&self, server: Option<&str>) {
        self.0.show_server(server);
    }

    fn show_models(&self, server: Option<&str>) {
        self.0.show_models_of(server);
    }
}

impl ide_ui_settings::ConnectorsHost for AppHost {
    fn connectors(&self, mtm: MainThreadMarker) -> Box<dyn ide_ui_settings::OutsidePage> {
        Box::new(Page(ConnectorsPage::new(mtm)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_over_counts_only_once_the_server_answered_with_the_marks() {
        let marks = ide_wire::Content::of(&ide_connectors::rights::Marks::default()).expect("the marks");
        assert_eq!(followed(Ok(Reply::Answer(Some(marks)))), Ok(()));
        assert!(followed(Ok(Reply::Answer(None))).is_err());
        assert!(followed(Err(Failure::Unreachable)).is_err());
        assert!(followed(Err(Failure::Refused("no".into()))).is_err());
    }
}

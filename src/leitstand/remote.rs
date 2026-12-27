//! The Software Factory in the server as the app reaches it (docs/phase-22.md, stage 4, E289): where the app's
//! bundle has the server app, orders run there and the views read and command them over `ide_wire`'s factory call;
//! while the server cannot be reached they show that instead of running orders here, since two runtimes would write
//! the same order logs (R119). A build without the server app, and the self-tests whose scripts drive the runtime
//! in the app, keep the local runtime. The server's questions for keys and tokens (R126) are answered here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_factory_client::{Calls, OWN, Route, tell_on};
use ide_leitstand::wire::{Account, Ask, Call, Event, Forge};
use ide_leitstand::{LoginHost, OwnAgentHost, WindowsHost};
use ide_wire::{Content, capability};

use crate::state::leitstand::{Hosts, Remote};
use crate::window::AppContext;

mod hosts;
mod sessions;

pub(crate) use hosts::is_remote;
#[cfg(test)]
use hosts::runs_orders;
pub(crate) use sessions::{factory_sessions, factory_way, host_factory_sessions};

impl Remote {
    /// The servers of the remote workspaces' machines, which run their orders.
    pub(crate) fn hosts(&self) -> &Hosts {
        &self.hosts
    }

    /// The views' calls to the factories, off the main thread.
    pub(crate) fn calls(&self) -> &Calls {
        &self.calls
    }

    /// Whether this app's orders run in the server.
    pub(crate) fn served(&self) -> bool {
        if let Some(served) = self.served.get() {
            return served;
        }
        // The other self-tests script the runtime in the app.
        let scripted = std::env::var_os("IDE_SELFTEST").is_some_and(|name| name != "leitstand-server");
        let served = !scripted && crate::server_link::has_server_app();
        self.served.set(Some(served));
        served
    }
}

pub(crate) fn served(cx: &AppContext) -> bool {
    cx.leitstand_runtime().remote().served()
}

/// Whether the orders of `root` run in a server: in the own one, or for a remote workspace in its machine's.
pub(crate) fn served_at(cx: &AppContext, root: &Path) -> bool {
    is_remote(root) || served(cx)
}

/// Why the orders of the remote workspace whose copy is `root` cannot run on its machine; `None` where they can, or
/// for a folder of this Mac.
pub(crate) fn why_not(root: &Path) -> Option<String> {
    let remote = ide_ui_remote::remote_of(root)?;
    if !remote.has_server() {
        return Some(splat_i18n::tf(
            "Die Software Factory eines entfernten Arbeitsbereichs läuft im {} Server dort. Installiere ihn über das Kontextmenü des Arbeitsbereichs.",
            &[&ide_core::identity().name],
        ));
    }
    if !remote.runs_there() {
        return Some(
            splat_i18n::t(
                "Die Software Factory läuft auf dem Server, sobald du dort „Auf dem Server ausführen“ erlaubst, etwa im Git-Panel.",
            )
            .to_owned(),
        );
    }
    let home = remote.home_there()?;
    let folder = remote.target().folder_in(&home);
    ide_project::trust::too_broad(Path::new(&folder), Path::new(&home)).then(|| {
        format!(
            "{}. {}",
            splat_i18n::t("Die Software Factory arbeitet nicht im ganzen Home-Ordner"),
            splat_i18n::t(
                "Sie arbeitet nur in einem Projektordner: Öffne auf dem Mac einen Ordner darin als eigenen entfernten Arbeitsbereich. Git, Tests und CI laufen im Home-Ordner weiter auf dem Server."
            )
        )
    })
}

/// Why the server that would run the orders of `root` cannot be spoken to although it answers: one of the two sides has
/// to be updated.
pub(crate) fn outdated(cx: &AppContext, root: &Path) -> Option<String> {
    let why = if is_remote(root) {
        cx.leitstand_runtime().remote().hosts().outdated(root)
    } else {
        cx.server().outdated()
    };
    why.map(|why| why.0)
}

/// The server that runs the orders of `root`, while it answers: the own one, or its machine's for a remote workspace.
pub(crate) fn route(cx: &AppContext, root: &Path) -> Option<Route> {
    if is_remote(root) {
        return cx.leitstand_runtime().remote().hosts().there(root, &cx.back());
    }
    own_route(cx)
}

fn own_route(cx: &AppContext) -> Option<Route> {
    Some(Route {
        client: cx.server().client()?,
        map: None,
        lane: OWN,
    })
}

/// The server is connected: every trusted folder of a window attaches, after the user's defaults.
pub(crate) fn connected(cx: &AppContext) {
    if !served(cx) {
        return;
    }
    cx.leitstand_runtime().remote().calls().forget();
    send_settings(cx);
    for root in shown(cx) {
        super::factory(cx, &root).attach();
        cx.leitstand().changed_elsewhere(&root);
    }
}

/// The server went away: the views of every folder show that it cannot be reached.
pub(crate) fn lost(cx: &AppContext) {
    if !served(cx) {
        return;
    }
    cx.leitstand_runtime().remote().calls().forget();
    for root in shown(cx) {
        cx.leitstand().changed_elsewhere(&root);
    }
}

/// The trusted folders the windows show.
fn shown(cx: &AppContext) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = cx
        .windows()
        .all()
        .iter()
        .filter(|window| !window.is_closed() && window.folder().is_trusted())
        .filter_map(|window| window.folder().project_root())
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Sends the user's defaults of orders with a revision that rises across launches, to the own server and to those of
/// the remote workspaces' machines.
pub(crate) fn send_settings(cx: &AppContext) {
    let call = settings_call();
    let own = served(cx).then(|| own_route(cx)).flatten();
    let machines = cx.leitstand_runtime().remote().hosts().connected(cx);
    for route in own.into_iter().chain(machines) {
        tell_on(cx, route, call.clone());
    }
}

fn settings_call() -> Call {
    let revision = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
    let defaults = crate::leitstand::defaults();
    Call::Settings { revision, defaults }
}

/// Takes the factory's events off the connection's thread to the main thread; false for every other event.
pub(crate) fn on_event(back: &crate::window::Back, event: Option<&ide_wire::Event>) -> bool {
    let Some(ide_wire::Event::Addon { addon, event }) = event else {
        return false;
    };
    if addon != capability::ORDERS {
        return false;
    }
    let (back, event) = (back.clone(), event.clone());
    crate::util::main_soon(move || {
        back.with(|cx| heard(cx, &event));
    });
    true
}

fn heard(cx: &AppContext, event: &Content) {
    match event.read::<Event>() {
        Ok(event) => took(cx, event),
        Err(error) => unread_event(&error),
    }
}

/// Reports an event of a factory in a server that this app cannot read, as one of a newer server's.
fn unread_event(error: &serde_json::Error) {
    ide_core::diag::report("reading an event of the factory in a server", error);
}

/// Takes in a factory's `event`, its paths as on this Mac.
fn took(cx: &AppContext, event: Event) {
    if matches!(event, Event::Changed(_) | Event::Activity(_)) {
        cx.leitstand_runtime().remote().calls().outdate();
    }
    match event {
        Event::Changed(root) => cx.leitstand().changed_elsewhere(&root),
        Event::Activity(root) => cx.refresh_activity(&root),
        Event::DraftStarted { root, draft, outcome } => {
            ide_ui_factory::draft_started(cx.factory_ui(), &root, &draft, outcome);
        }
        Event::Notify {
            root,
            order,
            title,
            body,
        } => cx.notify(&root, &order, title, &body),
    }
}

/// Answers the factory's `question` off the main thread, since keys, tokens and the forge take their time.
pub(crate) fn asked(cx: &AppContext, question: ide_server::Question) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let services = super::services::LeitstandServices {
        secrets: cx.secrets().store(),
        back: cx.back(),
    };
    crate::server_link::off_main(move || {
        let answer = match question.call.read::<Ask>() {
            Ok(ask) => answer(&services, ask),
            Err(error) => {
                ide_core::diag::report("reading a question of the factory in a server", error);
                None
            }
        };
        client.answer(&question, answer);
    });
}

fn answer(services: &super::services::LeitstandServices, ask: Ask) -> Option<Content> {
    let answer = match ask {
        Ask::Account(harness) => {
            let Some(harness) = (ide_session::accounts::Harness::ALL.into_iter()).find(|h| h.id() == harness) else {
                ide_core::diag::report("the account of an order's agent", format!("no such agent: {harness}"));
                return None;
            };
            let chosen = crate::agent_accounts::chosen(&*services.secrets, harness);
            Content::of(&chosen.as_ref().map(Account::of))
        }
        Ask::OwnChoice => Content::of(&services.own_choice()),
        Ask::OwnConfig { thread, root, choice } => {
            let config = services
                .own_config(thread, &root, &choice, Arc::new(NoDiagnostics))
                .inspect_err(|why| ide_core::diag::report("remote factory", format!("the own agent's settings: {why}")))
                .ok();
            Content::of(&config.map(|config| config.portable()))
        }
        Ask::Forge(root) => Content::of(&forge(&root)),
        Ask::Access(root) => Content::of(&crate::ci_panel::access(&root)),
        Ask::Limit(limit) => Content::of(&services.limit_reached(&limit)),
    };
    answer
        .inspect_err(|error| ide_core::diag::report("writing an answer to the factory in a server", error))
        .ok()
}

/// The service of `root`; `None` where it has none, or where the failure to find it was reported here.
fn forge(root: &Path) -> Option<Forge> {
    match crate::ci_panel::remote_client(root) {
        Ok((remote, client)) => Some(Forge::of(remote, client.forge(), client.token().map(str::to_string))),
        Err(ide_ci::Error::NotFound { .. }) => None,
        Err(error) => {
            ide_core::diag::report("finding the service of an order's folder", error);
            None
        }
    }
}

struct NoDiagnostics;

impl ide_agent::Diagnostics for NoDiagnostics {
    fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
        None
    }
}

#[cfg(test)]
mod tests;

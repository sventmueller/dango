//! The Software Factory in the server as the app reaches it (docs/phase-22.md, stage 4, E289): where the app's
//! bundle has the server app, orders run there and the views read and command them over `ide_wire`'s factory call;
//! while the server cannot be reached they show that instead of running orders here, since two runtimes would write
//! the same order logs (R119). A build without the server app, and self-tests, whose scripts drive the runtime in the
//! app, keep the local runtime. The server's questions for keys and tokens (R126) are answered here.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ide_leitstand::wire::{Account, Ask, Call, Event, Forge};
use ide_leitstand::{OwnAgentHost, WindowsHost};
use ide_session::SessionId;
use ide_ui_agent::Unreached;
use ide_wire::{Call as WireCall, Reply as WireReply};
use serde::de::DeserializeOwned;

use crate::context::AppContext;

mod calls;
mod hosts;
mod sessions;

pub(crate) use calls::{Read, call_then, read};
pub(crate) use hosts::{There, is_remote, runs_orders, session_of as host_session};
pub(crate) use sessions::{
    FACTORY_SESSIONS, factory_sessions, factory_way, host_factory_sessions, is_factory, is_host_factory,
};

/// How long a call the main thread waits for may take.
const ASK: Duration = Duration::from_secs(2);

/// Whether the factory runs in the server, decided once per launch.
#[derive(Default)]
pub(crate) struct Remote {
    served: Cell<Option<bool>>,
    hosts: hosts::Hosts,
    calls: calls::Calls,
}

impl Remote {
    /// The servers of the remote workspaces' machines, which run their orders (E305).
    pub(crate) fn hosts(&self) -> &hosts::Hosts {
        &self.hosts
    }

    /// The views' calls to the factories, off the main thread (E430).
    pub(crate) fn calls(&self) -> &calls::Calls {
        &self.calls
    }

    /// Whether this app's orders run in the server.
    pub(crate) fn served(&self) -> bool {
        if let Some(served) = self.served.get() {
            return served;
        }
        let served = std::env::var_os("IDE_SELFTEST").is_none() && crate::server_link::has_server_app();
        self.served.set(Some(served));
        served
    }
}

/// Whether `cx`'s orders run in the server.
pub(crate) fn served(cx: &AppContext) -> bool {
    cx.leitstand_runtime().remote().served()
}

/// Whether the orders of `root` run in a server: in the own one, or for a remote workspace in its machine's (E305).
pub(crate) fn served_at(cx: &AppContext, root: &Path) -> bool {
    is_remote(root) || served(cx)
}

/// Whether `call` goes to a server: about a remote workspace's folder, or while the own server runs the orders.
pub(crate) fn served_for(cx: &AppContext, call: &Call) -> bool {
    root_of(call).is_some_and(is_remote) || served(cx)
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

/// The factory of the remote workspace whose copy is `root`, while its machine's server answers.
pub(crate) fn there(cx: &AppContext, root: &Path) -> Option<There> {
    cx.leitstand_runtime().remote().hosts().there(root, &cx.back())
}

/// Why `reply`, which brought no answer, did not: a call the server did not answer leaves open whether it took
/// effect.
pub(crate) fn unreached(reply: Result<WireReply, ide_server::CallError>) -> Unreached {
    match reply {
        Err(ide_server::CallError::Expired | ide_server::CallError::Closed) => Unreached::Unanswered,
        _ => Unreached::Gone,
    }
}

/// Sends `call`, whose answer is nothing, to the factory `there` after the calls before it.
pub(crate) fn tell_there(cx: &AppContext, there: There, call: Call) {
    calls::tell_there(cx, there, call);
}

/// The answer of the own server, which `client` reaches, to `call`.
fn reply_with<T: DeserializeOwned>(client: &ide_server::Client, call: &Call) -> Result<T, Unreached> {
    let text = serde_json::to_string(call).map_err(|_| Unreached::Gone)?;
    match client.call(WireCall::Factory(text), ASK) {
        Ok(WireReply::Answer(Some(answer))) => serde_json::from_str(&answer).map_err(|_| Unreached::Gone),
        reply => Err(unreached(reply)),
    }
}

/// The folder `call` is about, which decides the server it goes to.
fn root_of(call: &Call) -> Option<&Path> {
    Some(match call {
        Call::Attach(root)
        | Call::TrustChanged(root)
        | Call::Panel(root)
        | Call::Board(root)
        | Call::Fleet(root)
        | Call::Metrics(root)
        | Call::Detail(root, _)
        | Call::ReviewFiles(root, _)
        | Call::Has(root)
        | Call::Notices(root)
        | Call::New(root, _)
        | Call::Command(root, _)
        | Call::CheckIssue(root, _)
        | Call::Spec(root, _)
        | Call::Worktree(root, _)
        | Call::OrderSession(root, _)
        | Call::DraftContext(root)
        | Call::Drafts(root)
        | Call::DraftId(root)
        | Call::SaveDraft(root, _)
        | Call::KeepFile(root, _, _)
        | Call::DiscardDraft(root, _)
        | Call::StartDraft(root, _)
        | Call::Setup(root)
        | Call::ChooseSetup { root, .. }
        | Call::TrySetup(root)
        | Call::ConfirmSetup(root)
        | Call::ReloadRules(root)
        | Call::Activity(root)
        | Call::WorkingIn(root) => root,
        Call::Settings { .. }
        | Call::StopTurn(_)
        | Call::Running
        | Call::Session(..)
        | Call::Tab(..)
        | Call::StartUserSession(_)
        | Call::EndUserSession(_)
        | Call::Handle(..) => return None,
    })
}

/// Sends `call`, whose answer is nothing, in order with the views' other calls.
pub(crate) fn tell(cx: &AppContext, call: &Call) {
    calls::tell(cx, call.clone());
}

/// The server is connected: every trusted folder of a window attaches, after the user's defaults.
pub(crate) fn connected(cx: &AppContext) {
    if !served(cx) {
        return;
    }
    cx.leitstand_runtime().remote().calls().forget();
    send_settings(cx);
    for root in shown(cx) {
        tell(cx, &Call::Attach(root.clone()));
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

/// Sends the user's defaults of orders with a revision that rises across launches (E294), to the own server and to
/// those of the remote workspaces' machines.
pub(crate) fn send_settings(cx: &AppContext) {
    let call = settings_call();
    if served(cx) {
        tell(cx, &call);
    }
    for there in cx.leitstand_runtime().remote().hosts().connected(cx) {
        calls::tell_there(cx, there, call.clone());
    }
}

fn settings_call() -> Call {
    let revision = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
    let defaults = crate::leitstand_ui::defaults();
    Call::Settings { revision, defaults }
}

/// Takes the factory's events and questions off the connection's thread to the main thread; false for every other
/// event.
pub(crate) fn on_event(back: &crate::leitstand::Back, event: Option<&ide_wire::Event>) -> bool {
    match event {
        Some(ide_wire::Event::Factory(text)) => {
            let (back, text) = (back.clone(), text.clone());
            crate::util::main_soon(move || {
                back.with(|cx| heard(cx, &text));
            });
            true
        }
        Some(ide_wire::Event::FactoryAsk { id, ask }) => {
            let (back, id, ask) = (back.clone(), *id, ask.clone());
            crate::util::main_soon(move || {
                back.with(|cx| asked(cx, id, ask));
            });
            true
        }
        _ => false,
    }
}

pub(crate) fn heard(cx: &AppContext, text: &str) {
    if let Ok(event) = serde_json::from_str::<Event>(text) {
        took(cx, event);
    }
}

/// Takes in a factory's `event`, its paths as on this Mac.
fn took(cx: &AppContext, event: Event) {
    match event {
        Event::Changed(root) => cx.leitstand().changed_elsewhere(&root),
        Event::Activity(root) => cx.refresh_activity(&root),
        Event::SessionFed(id) => crate::server_agents::factory_fed(cx, SessionId::new(id + FACTORY_SESSIONS)),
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

/// Answers the factory's question `id` off the main thread, since keys, tokens and the forge take their time.
pub(crate) fn asked(cx: &AppContext, id: i64, text: String) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let services = crate::host::LeitstandServices {
        secrets: cx.secrets().store(),
    };
    crate::server_link::off_main(move || {
        let answer = serde_json::from_str::<Ask>(&text)
            .ok()
            .and_then(|ask| answer(&services, ask));
        let _ = client.call(WireCall::Answer { id, answer }, ASK);
    });
}

fn answer(services: &crate::host::LeitstandServices, ask: Ask) -> Option<String> {
    let value = match ask {
        Ask::Account(harness) => {
            let harness = ide_session::accounts::Harness::ALL
                .into_iter()
                .find(|h| h.id() == harness)?;
            let chosen = crate::agent_accounts::chosen(&*services.secrets, harness);
            serde_json::to_value(chosen.as_ref().map(Account::of))
        }
        Ask::OwnChoice => serde_json::to_value(services.own_choice()),
        Ask::OwnConfig { thread, root, choice } => {
            let config = services
                .own_config(thread, &root, &choice, Arc::new(NoDiagnostics))
                .ok();
            serde_json::to_value(config.map(|config| config.portable()))
        }
        Ask::Forge(root) => serde_json::to_value(forge(&root)),
        Ask::Access(root) => serde_json::to_value(crate::ci_panel::access(&root)),
    };
    value.ok().and_then(|value| serde_json::to_string(&value).ok())
}

fn forge(root: &Path) -> Option<Forge> {
    let (remote, client) = crate::ci_panel::remote_client(root).ok()?;
    Some(Forge::of(remote, client.forge(), client.token().map(str::to_string)))
}

struct NoDiagnostics;

impl ide_agent::Diagnostics for NoDiagnostics {
    fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
        None
    }
}

#[cfg(test)]
mod tests;

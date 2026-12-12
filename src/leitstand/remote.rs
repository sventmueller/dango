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
use ide_wire::{Call as WireCall, Reply as WireReply};
use serde::de::DeserializeOwned;

use crate::context::AppContext;

mod sessions;

pub(crate) use sessions::{FACTORY_SESSIONS, factory_sessions};

/// How long a call the main thread waits for may take.
const ASK: Duration = Duration::from_secs(2);

/// Whether the factory runs in the server, decided once per launch.
#[derive(Default)]
pub(crate) struct Remote {
    served: Cell<Option<bool>>,
}

impl Remote {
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

/// The server's answer to `call`, read as `T`; `None` while no server with a factory answers.
pub(crate) fn ask<T: DeserializeOwned>(cx: &AppContext, call: &Call) -> Option<T> {
    let client = cx.server().client()?;
    let text = serde_json::to_string(call).ok()?;
    match client.call(WireCall::Factory(text), ASK) {
        Ok(WireReply::Answer(Some(answer))) => serde_json::from_str(&answer).ok(),
        _ => None,
    }
}

/// Sends `call`, whose answer is nothing, in order with the views' other calls.
pub(crate) fn tell(cx: &AppContext, call: &Call) {
    let _: Option<serde_json::Value> = ask(cx, call);
}

/// The server is connected: every trusted folder of a window attaches, after the user's defaults.
pub(crate) fn connected(cx: &AppContext) {
    if !served(cx) {
        return;
    }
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
        .filter(|window| !window.is_closed() && window.is_trusted())
        .filter_map(|window| window.project_root())
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Sends the user's defaults of orders with a revision that rises across launches (E294).
pub(crate) fn send_settings(cx: &AppContext) {
    let revision = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
    let defaults = crate::leitstand_ui::defaults();
    tell(cx, &Call::Settings { revision, defaults });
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

/// Takes in the server's factory event `text`.
pub(crate) fn heard(cx: &AppContext, text: &str) {
    let Ok(event) = serde_json::from_str::<Event>(text) else {
        return;
    };
    match event {
        Event::Changed(root) => cx.leitstand().changed_elsewhere(&root),
        Event::Activity(root) => cx.refresh_activity(&root),
        Event::SessionFed(id) => ide_ui_agent::session_fed(cx.agent(), SessionId::new(id + FACTORY_SESSIONS)),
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

/// An order's own agent reads no diagnostics.
struct NoDiagnostics;

impl ide_agent::Diagnostics for NoDiagnostics {
    fn diagnostics(&self, _path: Option<&Path>) -> Option<Vec<ide_agent::Diagnostic>> {
        None
    }
}

#[cfg(test)]
mod tests;

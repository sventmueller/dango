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
use ide_ui_agent::Unreached;
use ide_wire::{Content, capability};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::context::AppContext;

mod calls;
mod hosts;
mod kept;
mod sessions;

pub(crate) use calls::{call_then, read};
pub(crate) use hosts::{There, is_remote, runs_orders, session_of as host_session};
pub(crate) use kept::Read;
pub(crate) use sessions::{factory_sessions, factory_way, host_factory_sessions, is_factory, is_host_factory};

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

/// Why the server that would run the orders of `root` does not take them although it answers: one of the two sides has to
/// be updated.
pub(crate) fn not_taken(cx: &AppContext, root: &Path) -> Option<String> {
    let client = if is_remote(root) {
        match cx.leitstand_runtime().remote().hosts().found(root)? {
            Ok(client) => client,
            Err(why) => return Some(why.0),
        }
    } else if served(cx) {
        match cx.server().outdated() {
            Some(why) => return Some(why.0),
            None => cx.server().client()?,
        }
    } else {
        return None;
    };
    (!client.can(capability::ORDERS))
        .then(|| splat_i18n::t("Der Server bietet die Software Factory nicht an. Aktualisiere den Server.").to_owned())
}

/// The factory of the remote workspace whose copy is `root`, while its machine's server answers.
pub(crate) fn there(cx: &AppContext, root: &Path) -> Option<There> {
    cx.leitstand_runtime().remote().hosts().there(root, &cx.back())
}

/// The answer of the factory that `client` reaches to `call`; a call the server did not answer leaves open whether it
/// took effect. One under an id of its own ([`Call::once`]) runs at most once, so it may come again.
fn asked_factory(client: &ide_server::Client, call: &impl Serialize, wait: Duration) -> Result<Content, Unreached> {
    use ide_server::{AskError, SessionOutcome};
    let call = &Content::of(call).map_err(|_| Unreached::Gone)?;
    if call.once().is_some() {
        return match client.addon_once(capability::ORDERS, call, wait) {
            SessionOutcome::Answered(answer) => Ok(answer),
            SessionOutcome::Running | SessionOutcome::Unanswered | SessionOutcome::NotSent => {
                Err(Unreached::Unanswered)
            }
            SessionOutcome::Busy(_) => Err(Unreached::Unreachable),
            SessionOutcome::Unclear(_) => Err(Unreached::Unknowable),
            SessionOutcome::Absent
            | SessionOutcome::Refused(_)
            | SessionOutcome::Untrusted(_)
            | SessionOutcome::Unsupported(_)
            | SessionOutcome::Unreadable(_) => Err(Unreached::Gone),
        };
    }
    match client.addon(capability::ORDERS, call, wait) {
        Ok(Some(answer)) => Ok(answer),
        Err(AskError::Expired | AskError::Closed | AskError::NotSent) => Err(Unreached::Unanswered),
        // It did not run now, which says nothing of what it was about (E473).
        Err(AskError::Refused(why)) if why.passing => Err(Unreached::Unreachable),
        Err(AskError::Unsupported(why)) if why.is(ide_wire::refusal::UNKNOWN) => Err(Unreached::Unsupported),
        Ok(None) | Err(_) => Err(Unreached::Gone),
    }
}

/// A new id for a call that changes an order.
pub(crate) fn new_id() -> String {
    ide_thread::ThreadId::new().to_string()
}

/// Sends `call`, whose answer is nothing, to the factory `there` after the calls before it.
pub(crate) fn tell_there(cx: &AppContext, there: There, call: Call) {
    calls::tell_there(cx, there, call);
}

/// The answer of the own server, which `client` reaches, to `call`.
fn reply_with<T: DeserializeOwned>(client: &ide_server::Client, call: &Call) -> Result<T, Unreached> {
    asked_factory(client, call, ASK)?.read().map_err(|_| Unreached::Gone)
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
        | Call::Detail { root, .. }
        | Call::ReviewFiles { root, .. }
        | Call::Has(root)
        | Call::Notices(root)
        | Call::New { root, .. }
        | Call::Command { root, .. }
        | Call::CheckIssue { root, .. }
        | Call::Spec { root, .. }
        | Call::Worktree { root, .. }
        | Call::OrderSession { root, .. }
        | Call::DraftContext(root)
        | Call::Drafts(root)
        | Call::DraftId(root)
        | Call::SaveDraft { root, .. }
        | Call::KeepFile { root, .. }
        | Call::DiscardDraft { root, .. }
        | Call::StartDraft { root, .. }
        | Call::Setup(root)
        | Call::ChooseSetup { root, .. }
        | Call::TrySetup(root)
        | Call::ConfirmSetup(root)
        | Call::ReloadRules(root)
        | Call::Activity(root)
        | Call::WorkingIn(root) => root,
        Call::Settings { .. }
        | Call::StopTurn { .. }
        | Call::Running
        | Call::Tab { .. }
        | Call::StartUserSession { .. } => return None,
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

/// Takes the factory's events off the connection's thread to the main thread; false for every other event.
pub(crate) fn on_event(back: &crate::leitstand::Back, event: Option<&ide_wire::Event>) -> bool {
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
    if let Ok(event) = event.read::<Event>() {
        took(cx, event);
    }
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
    let services = crate::host::LeitstandServices {
        secrets: cx.secrets().store(),
    };
    crate::server_link::off_main(move || {
        let answer = (question.call.read::<Ask>().ok()).and_then(|ask| answer(&services, ask));
        client.answer(&question, answer);
    });
}

fn answer(services: &crate::host::LeitstandServices, ask: Ask) -> Option<Content> {
    let answer = match ask {
        Ask::Account(harness) => {
            let harness = ide_session::accounts::Harness::ALL
                .into_iter()
                .find(|h| h.id() == harness)?;
            let chosen = crate::agent_accounts::chosen(&*services.secrets, harness);
            Content::of(&chosen.as_ref().map(Account::of))
        }
        Ask::OwnChoice => Content::of(&services.own_choice()),
        Ask::OwnConfig { thread, root, choice } => {
            let config = services
                .own_config(thread, &root, &choice, Arc::new(NoDiagnostics))
                .ok();
            Content::of(&config.map(|config| config.portable()))
        }
        Ask::Forge(root) => Content::of(&forge(&root)),
        Ask::Access(root) => Content::of(&crate::ci_panel::access(&root)),
    };
    answer.ok()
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

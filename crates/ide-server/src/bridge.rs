//! The iPhone's way to the server without iCloud (docs/phase-22.md, E292, stage 5): over a paired network connection
//! the iPhone reads the same snapshot and threads the iCloud bridge writes and sends it the same commands, answered at
//! once with what a receipt and a detail would say. Both ways share who the server is to the iPhone ([`Identity`]),
//! and both hand what only a Mac client can do to that client ([`forward`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_companion::{
    Action, Answered, Command, Detail, Device, Forwarded, Outcome, Report, ThreadView, fit, from_json, to_json,
};
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_session::{Command as SessionCommand, Reply as SessionReply};
use ide_wire::{Call, ClientKind, Reply};
use splat_i18n::t;

use crate::cloud::carry::{self, Handled};
use crate::cloud::once::Begun;
use crate::cloud::prompted::Again;
use crate::cloud::state::{self, Agent, Ids};
use crate::cloud::{images, settings, snapshot, view};
use crate::hub::Hub;

/// How long a Mac client may take for a command handed to it, as long as a push may.
const FORWARD_WAIT: Duration = Duration::from_secs(120);

/// Who the server is to the iPhone: the prefix of its ids, its name and its kind of machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub prefix: String,
    pub name: String,
    pub device: Device,
}

impl Identity {
    /// The identity of a server whose app did not give one: from the machine's id on Linux.
    pub fn here() -> Identity {
        Identity {
            prefix: state::prefix(),
            name: state::host_name(),
            device: if cfg!(target_os = "linux") {
                Device::Linux
            } else {
                Device::Mac
            },
        }
    }

    pub(crate) fn ids(&self) -> Ids {
        Ids {
            prefix: self.prefix.clone(),
        }
    }
}

/// What wakes the iCloud bridge before its next round.
pub(crate) enum Wake {
    /// The workspaces changed.
    Changed,
    /// A Mac client answered command `command`.
    Answered { command: String, handled: Box<Handled> },
}

/// What the hub keeps of the iPhone's bridge.
pub(crate) struct Companion {
    identity: Mutex<Option<Identity>>,
    bridging: AtomicBool,
    wake: Mutex<Option<Sender<Wake>>>,
    /// The Git lines of workspaces no client reports, read again once they are a while old.
    git: crate::cloud::fresh::Fresh<ide_companion::GitSummary>,
    /// The CI lines of trusted workspaces no client reports, asked of the service again once a minute.
    ci: crate::cloud::fresh::Fresh<ide_companion::CiSummary>,
    /// The agents installed on this machine, searched for on the `PATH` again once a minute.
    agents: crate::cloud::fresh::Fresh<Vec<ide_companion::AgentOffer>>,
    /// The threads of Claude tabs whose session the server does not run yet.
    saved: crate::cloud::saved::Saved,
    /// The id each thread was first shown by (E404).
    names: crate::cloud::names::Names,
    /// The commands taken by either way (E410).
    once: crate::cloud::once::Once,
    /// The sessions the iPhone's commands opened (E417).
    opened: crate::cloud::born::Opened,
    /// The revision of each thread either way gives (E419).
    revisions: crate::cloud::revisions::Revisions,
    /// The lines the iPhone's prompts became (E409, E412).
    prompted: crate::cloud::prompted::Prompted,
    /// The launch new agent threads start with in tests, in place of the agent installed on this machine.
    #[cfg(test)]
    stand_in: Mutex<Option<ide_session::PortableLaunch>>,
}

impl Default for Companion {
    fn default() -> Self {
        Companion {
            identity: Mutex::default(),
            bridging: AtomicBool::default(),
            wake: Mutex::default(),
            git: crate::cloud::fresh::Fresh::default(),
            ci: crate::cloud::fresh::Fresh::new(std::time::Duration::from_secs(60)),
            agents: crate::cloud::fresh::Fresh::new(crate::cloud::catalogue::KEPT),
            saved: crate::cloud::saved::Saved::default(),
            names: crate::cloud::names::Names::default(),
            once: crate::cloud::once::Once::default(),
            opened: crate::cloud::born::Opened::default(),
            revisions: crate::cloud::revisions::Revisions::default(),
            prompted: crate::cloud::prompted::Prompted::default(),
            #[cfg(test)]
            stand_in: Mutex::default(),
        }
    }
}

impl Companion {
    /// Has new agent threads start `launch` in their folder, for tests.
    #[cfg(test)]
    pub(crate) fn use_stand_in(&self, launch: ide_session::PortableLaunch) {
        *ide_core::LockRepairing::lock_repairing(&self.stand_in, "the stand-in launch", |_| {}) = Some(launch);
    }

    /// The launch of [`Self::use_stand_in`] moved to `folder`.
    #[cfg(test)]
    pub(crate) fn stand_in(&self, folder: &std::path::Path) -> Option<ide_session::PortableLaunch> {
        let mut launch =
            ide_core::LockRepairing::lock_repairing(&self.stand_in, "the stand-in launch", |_| {}).clone()?;
        launch.folder = folder.to_path_buf();
        Some(launch)
    }

    /// The agents installed on this machine.
    pub(crate) fn agents(&self) -> &crate::cloud::fresh::Fresh<Vec<ide_companion::AgentOffer>> {
        &self.agents
    }

    /// The CI lines of trusted workspaces no client reports.
    pub(crate) fn ci(&self) -> &crate::cloud::fresh::Fresh<ide_companion::CiSummary> {
        &self.ci
    }

    /// The threads of Claude tabs whose session the server does not run yet.
    pub(crate) fn saved(&self) -> &crate::cloud::saved::Saved {
        &self.saved
    }

    /// The id each thread was first shown by.
    pub(crate) fn names(&self) -> &crate::cloud::names::Names {
        &self.names
    }

    /// The commands taken by either way.
    pub(crate) fn once(&self) -> &crate::cloud::once::Once {
        &self.once
    }

    /// The sessions the iPhone's commands opened.
    pub(crate) fn opened(&self) -> &crate::cloud::born::Opened {
        &self.opened
    }

    /// The revision of each thread either way gives.
    pub(crate) fn revisions(&self) -> &crate::cloud::revisions::Revisions {
        &self.revisions
    }

    /// The lines the iPhone's prompts became.
    pub(crate) fn prompted(&self) -> &crate::cloud::prompted::Prompted {
        &self.prompted
    }

    /// The Git lines of workspaces no client reports.
    pub(crate) fn git(&self) -> &crate::cloud::fresh::Fresh<ide_companion::GitSummary> {
        &self.git
    }

    pub(crate) fn identity(&self) -> Identity {
        self.identity
            .lock_ignoring_poison()
            .get_or_insert_with(Identity::here)
            .clone()
    }

    pub(crate) fn set_identity(&self, identity: Identity) {
        *self.identity.lock_ignoring_poison() = Some(identity);
    }

    /// Whether the iCloud bridge writes for the iPhone, so the app does not.
    pub(crate) fn bridging(&self) -> bool {
        self.bridging.load(Ordering::Relaxed)
    }

    /// Sets whether the bridge writes, and says whether that changed.
    pub(crate) fn set_bridging(&self, on: bool) -> bool {
        self.bridging.swap(on, Ordering::Relaxed) != on
    }

    /// The channel the iCloud bridge listens to, made once for the bridge that starts.
    pub(crate) fn channel(&self) -> (Sender<Wake>, mpsc::Receiver<Wake>) {
        let (sender, receiver) = mpsc::channel();
        *self.wake.lock_ignoring_poison() = Some(sender.clone());
        (sender, receiver)
    }

    /// Lets the iCloud bridge write the change soon.
    pub(crate) fn changed(&self) {
        if let Some(wake) = self.wake.lock_ignoring_poison().as_ref() {
            let _ = wake.send(Wake::Changed);
        }
    }
}

/// Answers a call about the iPhone or the workspaces from the client of hub connection `connection`.
pub(crate) fn answer(hub: &Hub, connection: u64, kind: Option<ClientKind>, call: Call) -> Reply {
    match call {
        Call::ReportWorkspaces(json) if kind == Some(ClientKind::Mac) => {
            let Some(report) = from_json::<Report>(&json) else {
                return refused("not a report");
            };
            let protocol = hub
                .client(connection)
                .map_or(ide_wire::OLDEST_PROTOCOL, |client| client.protocol());
            let adopt = hub.tabs().report(connection, protocol, report);
            hub.companion().changed();
            Reply::Companion(to_json(&adopt))
        }
        Call::ReportWorkspaces(_) => refused("only a Mac client reports its windows"),
        Call::Workspaces
        | Call::CreateWorkspace(_)
        | Call::RemoveWorkspace { .. }
        | Call::RenameWorkspace { .. }
        | Call::MoveWorkspace { .. }
        | Call::TrustWorkspace { .. }
        | Call::BrowseFolders { .. } => crate::workspaces::answer(hub, call),
        Call::Tabs { .. }
        | Call::OpenTab(_)
        | Call::StartTab { .. }
        | Call::CloseTab { .. }
        | Call::RenameTab { .. }
        | Call::MoveTab { .. }
        | Call::RegisterTab(_) => crate::tabs::serve::answer(hub, call),
        Call::CompanionBridge => {
            let companion = hub.companion();
            let prefix = companion.bridging().then(|| companion.identity().prefix);
            Reply::Companion(to_json(&prefix))
        }
        Call::CompanionSnapshot => {
            // Without an answer from the agents' thread the snapshot would drop every session (E405).
            let Some(agents) = state::running(hub) else {
                return refused(t("Der Server antwortet nicht."));
            };
            snapshot::name_pending(hub, &agents);
            let identity = hub.companion().identity();
            Reply::Companion(snapshot::snapshot(hub, &agents, &identity).to_json())
        }
        Call::CompanionThread { session } => match thread(hub, &session) {
            Some(json) => Reply::Companion(json),
            None => refused(t("Die Sitzung gibt es auf dem Server nicht mehr.")),
        },
        Call::CompanionCommand(json) => match from_json::<Command>(&json) {
            Some(command) => Reply::Companion(to_json(&carry_out_now(hub, &command))),
            None => refused("not a command"),
        },
        _ => refused("not a call about the iPhone"),
    }
}

/// Whether `call` is answered by [`answer`] and may take long, so it runs off the connection's reader.
pub(crate) fn is_slow(call: &Call) -> bool {
    crate::tabs::serve::is_slow(call)
        || matches!(
            call,
            Call::CompanionSnapshot
                | Call::CompanionThread { .. }
                | Call::CompanionCommand(_)
                | Call::CreateWorkspace(_)
                | Call::RemoveWorkspace { .. }
                | Call::TrustWorkspace { .. }
        )
}

/// The thread record's JSON of agent session `session` with its revision, as the iCloud bridge writes it (E419); an
/// id the server named the thread by earlier reads what runs now (E404).
fn thread(hub: &Hub, session: &str) -> Option<String> {
    let identity = hub.companion().identity();
    let ids = identity.ids();
    let agents = state::running(hub)?;
    let now = crate::cloud::names::resolve(hub, &ids, &agents, session);
    let Some(id) = ids.agent_of(&now) else {
        let json = hub.companion().saved().thread(hub, &ids, &agents, session)?;
        return Some(crate::cloud::revisions::stamped(hub, session, &json));
    };
    let SessionReply::Thread(thread) = state::command(hub, id, &SessionCommand::Thread)? else {
        return None;
    };
    let agent = Agent {
        id,
        thread: *thread,
        finished: 0,
    };
    let mut shown = thread_view_as(hub, session, &ids, &agent);
    let json = fit(&mut shown, crate::cloud::revisions::FIT_BYTES);
    Some(crate::cloud::revisions::stamped(hub, session, &json))
}

/// Agent session `agent` as the iPhone shows it, with the model, effort and mode it runs with and offers.
pub(crate) fn thread_view(hub: &Hub, ids: &Ids, agent: &Agent) -> ThreadView {
    let session = crate::cloud::names::of_agent(hub, ids, agent, None);
    thread_view_as(hub, &session, ids, agent)
}

/// [`thread_view`] under the id `session` the iPhone asked by.
fn thread_view_as(hub: &Hub, session: &str, ids: &Ids, agent: &Agent) -> ThreadView {
    let workspace = workspace_of_agent(hub, ids, agent);
    let mut shown = view::view(session, &workspace, &agent.thread);
    settings::offered(hub, agent).fill(&mut shown);
    hub.companion()
        .prompted()
        .name_lines(agent.id, &agent.thread, &mut shown);
    shown
}

/// The id of the workspace agent session `agent` is shown in: that of the tab naming it, else that of its folder.
pub(crate) fn workspace_of_agent(hub: &Hub, ids: &Ids, agent: &Agent) -> String {
    let kept = hub.tabs().kept();
    let conversation = agent.thread.session();
    let named = kept.workspaces.iter().find(|workspace| {
        workspace.tabs.iter().any(|tab| {
            tab.session == Some(agent.id)
                || conversation.is_some_and(|c| tab.backing == ide_companion::Backing::Agent(c.to_owned()))
        })
    });
    ids.workspace(named.map_or(agent.thread.cwd(), |workspace| &workspace.folder))
}

/// Carries out `command` and waits for it, as the direct way answers at once; one that came before, either way, is
/// answered as it ended, not run again (E410).
fn carry_out_now(hub: &Hub, command: &Command) -> Answered {
    let identity = hub.companion().identity();
    if !command.is_for(&identity.prefix) {
        return answered(carry::refused(t("Der Befehl ist für ein anderes Gerät.")));
    }
    let now = crate::cloud::bridge::now_ms();
    if command.expired(now) {
        return answered(carry::refused(t("Der Befehl kam zu spät auf dem Server an.")));
    }
    let once = hub.companion().once();
    let lasting = crate::cloud::once::lasting(&command.action);
    match once.begin(&command.id, command.sent, now, lasting) {
        Begun::New => {}
        Begun::Ended(handled, _) => match crate::cloud::prompted::again(hub, &identity.ids(), command, *handled) {
            Again::Answer(handled) => return answered(*handled),
            Again::Run => {}
            Again::Busy => return answered(once.wait(&command.id, FORWARD_WAIT).unwrap_or_else(carry::unknown)),
        },
        Begun::Running => return answered(once.wait(&command.id, FORWARD_WAIT).unwrap_or_else(carry::unknown)),
        Begun::Refused(why) => return answered(Handled::NotRun(why)),
    }
    let files = images::inline(&command.action);
    if !images::complete(&command.action, &files) {
        once.drop_it(&command.id);
        return answered(images::lost());
    }
    let Some(agents) = state::running(hub) else {
        once.drop_it(&command.id);
        return answered(carry::refused(t("Der Server antwortet nicht.")));
    };
    let images = images::attachments(&command.action, files);
    let sent = images.clone();
    let noted = (command.id.as_str(), &command.action, sent.as_slice());
    let carried = crate::cloud::prompted::noting(hub, &identity.ids(), &agents, noted, || {
        crate::cloud::born::noting(hub, &command.id, &command.action, || {
            carry::carry_out_keyed(hub, &identity, &agents, &command.action, images, Some(&command.id))
        })
    });
    let handled = match carried {
        Handled::Forward { connection, action } => forward(hub, &identity, connection, action, &command.id),
        handled => handled,
    };
    once.end(&command.id, &handled);
    answered(handled)
}

fn answered(handled: Handled) -> Answered {
    let unclear = matches!(handled, Handled::Unclear(_));
    let (outcome, detail, asset) = match handled {
        Handled::Done | Handled::Silent => (Outcome::Done, None, None),
        Handled::Detail(detail) => (Outcome::Done, Some(detail), None),
        Handled::DetailAsset(detail, file) => match inline_asset(&file) {
            Ok(asset) => (Outcome::Done, Some(detail), Some(asset)),
            Err(why) => (Outcome::Refused(why.0), None, None),
        },
        Handled::Refused(why) | Handled::Unclear(why) | Handled::NotRun(why) => (Outcome::Refused(why), None, None),
        Handled::Forward { .. } => (
            Outcome::Refused(t("Der Mac hat nicht geantwortet.").to_owned()),
            None,
            None,
        ),
    };
    Answered {
        outcome,
        detail,
        asset,
        unclear,
    }
}

/// File `file` in base64 for the direct way, which has no assets.
fn inline_asset(file: &std::path::Path) -> Result<String, Explained> {
    use base64::Engine;
    let unread = |_| Explained(t("Eine Datei ließ sich nicht lesen oder schreiben.").to_owned());
    if std::fs::metadata(file).map_err(unread)?.len() > ide_companion::MAX_PREVIEW_BYTES {
        return Err(Explained(t("Die Datei ist zu groß für das iPhone.").to_owned()));
    }
    let bytes = std::fs::read(file).map_err(unread)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Hands `action` of the iPhone's command `command`, addressed with the client's ids, to the Mac client of hub
/// connection `connection` and waits for its answer; a terminal it opened is named back as the iPhone knows it.
pub(crate) fn forward(hub: &Hub, identity: &Identity, connection: u64, action: Action, command: &str) -> Handled {
    let Some(client) = hub.client(connection) else {
        return carry::refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    };
    let (tell, heard) = mpsc::channel();
    client.ask_companion(
        to_json(&action),
        Some(command.to_owned()),
        FORWARD_WAIT,
        Box::new(move |answer| {
            let _ = tell.send(answer);
        }),
    );
    let Some(forwarded) = heard
        .recv()
        .ok()
        .flatten()
        .and_then(|json| from_json::<Forwarded>(&json))
    else {
        // The Mac may have carried the command out before its answer was lost.
        return Handled::Unclear(t("Der Mac hat nicht rechtzeitig geantwortet.").to_owned());
    };
    let detail = forwarded.detail.as_deref().and_then(from_json::<Detail>);
    match (forwarded.outcome, detail) {
        (Outcome::Refused(why), _) if forwarded.unclear => Handled::Unclear(why),
        (Outcome::Refused(why), _) => Handled::Refused(why),
        (Outcome::Done, None) if forwarded.detail.is_some() => {
            carry::refused(t("Die Antwort des Macs ließ sich nicht lesen."))
        }
        (Outcome::Done, None) => Handled::Done,
        (Outcome::Done, Some(mut detail)) => {
            if let Detail::Text(tail) = &mut detail
                && let Some(session) = &tail.session
            {
                let agents = state::agents(hub);
                tail.session = snapshot::shown_id(hub, &agents, &identity.ids(), session);
            }
            match forwarded.asset {
                Some(file) => Handled::DetailAsset(detail, file),
                None => Handled::Detail(detail),
            }
        }
    }
}

fn refused(reason: &str) -> Reply {
    Reply::Refused {
        reason: reason.to_owned(),
    }
}

/// Starts the iCloud bridge over `store` as `identity` on a thread of its own; it writes for the iPhone while the
/// store is ready, which the app learns through [`Call::CompanionBridge`] and then stops writing itself.
pub fn start(hub: &Arc<Hub>, store: impl crate::cloud::Store, identity: Identity) {
    hub.companion().set_identity(identity.clone());
    let channel = hub.companion().channel();
    let weak = Arc::downgrade(hub);
    let started = std::thread::Builder::new()
        .name("server-cloud".into())
        .spawn(move || crate::cloud::bridge::run(store, weak, identity, channel));
    if let Err(error) = started {
        eprintln!("ide-server: no thread for iCloud: {error}");
    }
}

/// Lets a running iCloud bridge read the commands at once, as a push about one asks.
pub fn wake(hub: &Hub) {
    hub.companion().changed();
}

#[cfg(test)]
mod tests;

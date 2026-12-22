//! The iPhone's way to the server without iCloud (docs/phase-22.md, E292, stage 5): over a paired network connection
//! the iPhone reads the same snapshot and threads the iCloud bridge writes and sends it the same commands, answered at
//! once with what a receipt and a detail would say. Both ways share who the server is to the iPhone ([`Identity`]),
//! and both hand what only a Mac client can do to that client ([`forward`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_companion::wire::{PhoneCall, PhoneEvent, UNKNOWN_COMMAND, WindowCall};
use ide_companion::{Action, Answered, Command, Detail, Device, Forwarded, Outcome, ThreadView, fit, from_json};
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explained;
use ide_session::{Command as SessionCommand, Reply as SessionReply};
use ide_thread::actor::{self, Actor};
use ide_wire::capability::{CI, PHONE, WINDOW};
use ide_wire::{Call, Content, Refusal, Reply, refusal};
use splat_i18n::t;

use crate::cloud::commands::{self, By, Handled};
use crate::cloud::prompt_lines::Again;
use crate::cloud::run_once::Begun;
use crate::cloud::state::{self, Agent, Ids};
use crate::cloud::{images, settings, snapshot, view};
use crate::hub::Hub;
use crate::tabs::workspace_list::Asker;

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
    /// Whether a [`Wake::Changed`] waits for the bridge, so changes that come faster than its rounds queue one wake.
    change_waits: AtomicBool,
    /// The Git lines of workspaces no client reports, read again once they are a while old.
    git: crate::cloud::slow_cache::Fresh<ide_companion::GitSummary>,
    /// The CI lines of trusted workspaces no client reports, asked of the service again once a minute.
    ci: crate::cloud::slow_cache::Fresh<ide_companion::CiSummary>,
    /// The agents installed on this machine, searched for on the `PATH` again once a minute.
    agents: crate::cloud::slow_cache::Fresh<Vec<ide_companion::AgentOffer>>,
    /// The threads of Claude tabs whose session the server does not run yet.
    saved: crate::cloud::saved::Saved,
    /// The id each thread was first shown by (E404).
    names: crate::cloud::names::Names,
    /// The commands taken by either way (E410).
    once: crate::cloud::run_once::Once,
    /// The sessions the iPhone's commands opened (E417).
    opened: crate::cloud::opened_by::Opened,
    /// The revision of each thread either way gives (E419).
    revisions: crate::cloud::revisions::Revisions,
    /// The lines the iPhone's prompts became (E409, E412).
    prompted: crate::cloud::prompt_lines::Prompted,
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
            change_waits: AtomicBool::default(),
            git: crate::cloud::slow_cache::Fresh::default(),
            ci: crate::cloud::slow_cache::Fresh::new(std::time::Duration::from_secs(60)),
            agents: crate::cloud::slow_cache::Fresh::new(crate::cloud::catalogue::KEPT),
            saved: crate::cloud::saved::Saved::default(),
            names: crate::cloud::names::Names::default(),
            once: crate::cloud::run_once::Once::default(),
            opened: crate::cloud::opened_by::Opened::default(),
            revisions: crate::cloud::revisions::Revisions::default(),
            prompted: crate::cloud::prompt_lines::Prompted::default(),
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
    pub(crate) fn agents(&self) -> &crate::cloud::slow_cache::Fresh<Vec<ide_companion::AgentOffer>> {
        &self.agents
    }

    /// The CI lines of trusted workspaces no client reports.
    pub(crate) fn ci(&self) -> &crate::cloud::slow_cache::Fresh<ide_companion::CiSummary> {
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
    pub(crate) fn once(&self) -> &crate::cloud::run_once::Once {
        &self.once
    }

    /// The sessions the iPhone's commands opened.
    pub(crate) fn opened(&self) -> &crate::cloud::opened_by::Opened {
        &self.opened
    }

    /// The revision of each thread either way gives.
    pub(crate) fn revisions(&self) -> &crate::cloud::revisions::Revisions {
        &self.revisions
    }

    /// The lines the iPhone's prompts became.
    pub(crate) fn prompted(&self) -> &crate::cloud::prompt_lines::Prompted {
        &self.prompted
    }

    /// The Git lines of workspaces no client reports.
    pub(crate) fn git(&self) -> &crate::cloud::slow_cache::Fresh<ide_companion::GitSummary> {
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

    /// The channel the iCloud bridge listens to, made once for the bridge that starts. It needs no bound: changes queue a
    /// single wake until the bridge heard it ([`Companion::change_heard`]), and answers come one per command handed on.
    pub(crate) fn channel(&self) -> (Sender<Wake>, mpsc::Receiver<Wake>) {
        let (sender, receiver) = mpsc::channel();
        let mut wake = self.wake.lock_ignoring_poison();
        *wake = Some(sender.clone());
        self.change_waits.store(false, Ordering::Release);
        (sender, receiver)
    }

    /// Lets the iCloud bridge write the change soon; a change while one waits joins it, as the bridge's round reads
    /// everything as it is then.
    pub(crate) fn changed(&self) {
        let wake = self.wake.lock_ignoring_poison();
        if self.change_waits.swap(true, Ordering::AcqRel) {
            return;
        }
        let sent = wake.as_ref().is_some_and(|wake| wake.send(Wake::Changed).is_ok());
        if !sent {
            self.change_waits.store(false, Ordering::Release);
        }
    }

    /// The bridge took the wake of a change and reads everything after this; the next change wakes it again.
    pub(crate) fn change_heard(&self) {
        self.change_waits.store(false, Ordering::Release);
    }
}

/// The refusal of the method `name`, which the server does not know.
pub(crate) fn unknown(name: &str) -> Refusal {
    Refusal::coded(refusal::UNKNOWN, format!("the server does not know the call `{name}`"))
}

/// Reads `call` of the add-on `addon` as a `T`, or says why it is none.
pub(crate) fn read_addon<T: serde::de::DeserializeOwned>(addon: &str, call: &Content) -> Result<T, Refusal> {
    call.read_method().map_err(|why| match call.method() {
        Some(name) if why.is(refusal::UNKNOWN) => unknown(&format!("{addon}/{name}")),
        _ => why,
    })
}

/// Answers a call about the iPhone or the workspaces from the client of hub connection `connection`.
pub(crate) fn answer(hub: &Hub, connection: u64, call: Call) -> Reply {
    match call {
        Call::Addon { addon, call } => {
            let answered = match addon.as_str() {
                PHONE => read_addon(PHONE, &call)
                    .map_err(|why| unknown_action(&call).unwrap_or(why))
                    .and_then(|call| phone(hub, connection, call))
                    .map(Some),
                WINDOW => read_addon(WINDOW, &call).and_then(|call| window(hub, connection, call)),
                CI => read_addon(CI, &call).and_then(|call| ci(hub, connection, call)),
                _ => Err(Refusal::coded(refusal::UNKNOWN, format!("the server has no `{addon}`"))),
            };
            match answered {
                Ok(answer) => Reply::Answer(answer),
                Err(why) => Reply::Refused(why),
            }
        }
        Call::Workspaces
        | Call::CreateWorkspace(_)
        | Call::RemoveWorkspace { .. }
        | Call::RenameWorkspace { .. }
        | Call::MoveWorkspace { .. }
        | Call::TrustWorkspace { .. }
        | Call::BrowseFolders { .. } => crate::workspaces::answer_from(hub, call, &asker(hub, connection)),
        Call::Tabs { .. }
        | Call::OpenTab(_)
        | Call::StartTab { .. }
        | Call::CloseTab { .. }
        | Call::RenameTab { .. }
        | Call::MoveTab { .. }
        | Call::RegisterTab(_) => crate::tabs::serve::answer(hub, call, &asker(hub, connection).actor),
        _ => Reply::refused("not a call about the iPhone"),
    }
}

/// Who the client of `connection` is; one that is gone by now has no origin, so it counts as the one that may least.
fn asker(hub: &Hub, connection: u64) -> Asker {
    (hub.client(connection)).map_or_else(
        || Asker::phone(Actor::of(actor::PHONE)),
        |client| client.origin().asker(),
    )
}

/// The refusal of a phone's command that `call` carries, where the server does not know its action.
fn unknown_action(call: &Content) -> Option<Refusal> {
    #[derive(serde::Deserialize)]
    struct Sent {
        params: Carried,
    }
    #[derive(serde::Deserialize)]
    struct Carried {
        action: Content,
    }
    let why = (call.read::<Sent>().ok()?.params.action).read_call::<Action>().err()?;
    (why.is(refusal::UNKNOWN)).then(|| Refusal::coded(UNKNOWN_COMMAND, "the server does not know the command"))
}

/// What the server tells in JSON, or the refusal where it cannot be written.
fn told(content: serde_json::Result<Content>) -> Result<Content, Refusal> {
    content.map_err(|error| Refusal::from(error.to_string()))
}

/// Takes in what the windows of the client of `connection` show.
fn window(hub: &Hub, connection: u64, call: WindowCall) -> Result<Option<Content>, Refusal> {
    let WindowCall::Report(report) = call;
    if !hub.client(connection).is_some_and(|client| client.has_windows()) {
        return Err("only a client with windows of the user reports them".into());
    }
    hub.tabs().report(connection, report);
    hub.companion().changed();
    Ok(None)
}

/// Takes the user's CI host rules, which decide where tokens go, so only from the user's own desktop client.
fn ci(hub: &Hub, connection: u64, call: ide_ci::wire::Call) -> Result<Option<Content>, Refusal> {
    let ide_ci::wire::Call::HostRules { revision, entries } = call;
    if !hub.client(connection).is_some_and(|client| client.has_windows()) {
        return Err("only a client with windows of the user sets the rules".into());
    }
    hub.ci_hosts().take(revision, entries);
    Ok(None)
}

/// Answers what the client of `connection` asks for the iPhone.
fn phone(hub: &Hub, connection: u64, call: PhoneCall) -> Result<Content, Refusal> {
    match call {
        PhoneCall::Bridge => {
            let companion = hub.companion();
            let prefix = companion.bridging().then(|| companion.identity().prefix);
            told(Content::of(&prefix))
        }
        PhoneCall::Snapshot => {
            // Without an answer from the agents' thread the snapshot would drop every session (E405).
            let agents = state::running(hub).ok_or(t("Der Server antwortet nicht."))?;
            snapshot::name_conversations(hub, &agents);
            let identity = hub.companion().identity();
            told(Content::from_text(
                snapshot::snapshot(hub, &agents, &identity).to_json(),
            ))
        }
        PhoneCall::Thread { session } => {
            let json = thread(hub, &session).ok_or(t("Die Sitzung gibt es auf dem Server nicht mehr."))?;
            told(Content::from_text(json))
        }
        PhoneCall::Command(command) => told(Content::of(&carry_out_now(hub, &command, asker(hub, connection).actor))),
    }
}

/// Whether `call` of the iPhone's add-on is a command, which may begin work.
pub(crate) fn is_command(call: &Content) -> bool {
    call.method().is_some_and(|name| name == "command")
}

/// Whether `call` is answered by [`answer`] and may take long, so it runs off the connection's reader.
pub(crate) fn is_slow(call: &Call) -> bool {
    match call {
        Call::Addon { addon, call } => addon == PHONE && call.method().is_none_or(|name| name != "bridge"),
        Call::CreateWorkspace(_) | Call::RemoveWorkspace { .. } | Call::TrustWorkspace { .. } => true,
        call => crate::tabs::serve::is_slow(call),
    }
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

/// Carries out `command` of `actor` and waits for it, as the direct way answers at once; one that came before, either way, is
/// answered as it ended, not run again (E410).
pub(crate) fn carry_out_now(hub: &Hub, command: &Command, actor: Actor) -> Answered {
    let identity = hub.companion().identity();
    if !command.is_for(&identity.prefix) {
        return answered(commands::refused(t("Der Befehl ist für ein anderes Gerät.")));
    }
    let now = crate::cloud::bridge::now_ms();
    if command.expired(now) {
        return answered(commands::refused(t("Der Befehl kam zu spät auf dem Server an.")));
    }
    let once = hub.companion().once();
    let sort = crate::cloud::run_once::Sort::of(&command.action);
    match once.begin(&command.id, (command.sent, now), sort) {
        Begun::New => {}
        Begun::Ended(handled, _) => match crate::cloud::prompt_lines::again(hub, &identity.ids(), command, *handled) {
            Again::Answer(handled) => return answered(*handled),
            Again::Run => {}
            Again::Busy => return answered(once.wait(&command.id, FORWARD_WAIT).unwrap_or_else(commands::unknown)),
        },
        Begun::Running => return answered(once.wait(&command.id, FORWARD_WAIT).unwrap_or_else(commands::unknown)),
        Begun::Refused(why) => return answered(Handled::NotRun(why)),
    }
    let files = images::inline(&command.action);
    if !images::complete(&command.action, &files) {
        once.drop_it(&command.id);
        return answered(images::lost());
    }
    let Some(agents) = state::running(hub) else {
        once.drop_it(&command.id);
        return answered(commands::refused(t("Der Server antwortet nicht.")));
    };
    let images = images::attachments(&command.action, files);
    let sent = images.clone();
    let by = By {
        key: Some(&command.id),
        actor,
        sent: Some(command.sent),
    };
    let noted = (command.id.as_str(), &command.action, sent.as_slice());
    let carried = crate::cloud::prompt_lines::noting(hub, &identity.ids(), &agents, noted, || {
        crate::cloud::opened_by::noting(hub, &command.id, &command.action, || {
            commands::carry_out_keyed(hub, &identity, &agents, &command.action, images, &by)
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
        return commands::refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    };
    let asked = Content::of(&PhoneEvent::Carry {
        action,
        command: Some(command.to_owned()),
    });
    let Ok(asked) = asked else {
        return commands::refused(t("Dafür muss Dango auf dem Mac geöffnet sein."));
    };
    let (tell, heard) = mpsc::channel();
    let answered = Box::new(move |answer| {
        let _ = tell.send(answer);
    });
    client.ask(PHONE, asked, FORWARD_WAIT, answered);
    let answer: Option<Content> = heard.recv().ok().flatten();
    let Some(forwarded) = answer.and_then(|answer| answer.read::<Forwarded>().ok()) else {
        // The Mac may have carried the command out before its answer was lost.
        return Handled::Unclear(t("Der Mac hat nicht rechtzeitig geantwortet.").to_owned());
    };
    let detail = forwarded.detail.as_deref().and_then(from_json::<Detail>);
    match (forwarded.outcome, detail) {
        (Outcome::Refused(why), _) if forwarded.unclear => Handled::Unclear(why),
        (Outcome::Refused(why), _) => Handled::Refused(why),
        (Outcome::Done, None) if forwarded.detail.is_some() => {
            commands::refused(t("Die Antwort des Macs ließ sich nicht lesen."))
        }
        (Outcome::Done, None) => Handled::Done,
        (Outcome::Done, Some(mut detail)) => {
            if let Detail::Text(tail) = &mut detail
                && let Some(session) = &tail.session
            {
                // Without an answer the tab goes by its client's id, which resolves to its session once one comes.
                let agents = state::running(hub).unwrap_or_default();
                tail.session = snapshot::shown_id(hub, &agents, &identity.ids(), session);
            }
            match forwarded.asset {
                Some(file) => Handled::DetailAsset(detail, file),
                None => Handled::Detail(detail),
            }
        }
    }
}

/// Starts the iCloud bridge over `store` as `identity` on a thread of its own; it writes for the iPhone while the
/// store is ready, which the app learns through [`PhoneCall::Bridge`] and then stops writing itself.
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

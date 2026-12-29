//! One round of the bridge after another: read the commands and the iPhone's presence, carry out what is for this
//! server, then write its state, its threads, its answers and the terminals the iPhone watches. The round's end says
//! when the next starts: in 2 s while the iPhone is in front, else in 60 s (R131).

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_cloud::{Priority, Value};
use ide_companion::viewers::{self, Viewers};
use ide_companion::{
    ALIVE_EVERY_MS, ALIVE_PREFIX, ASK_ALLOW, ASK_DENY, ASK_ENTRY, ASK_TOKEN, ASK_TYPE, Action, COMMAND_AHEAD_MS,
    COMMAND_FIELD, COMMAND_TYPE, Command, DETAIL_AT, DETAIL_FIELD, DETAIL_LIFETIME_MS, DETAIL_TYPE, Detail, FIELD,
    HERE_LIFETIME_MS, HERE_PREFIX, LIVE_WATCH_MS, Outcome, RECEIPT_FIELD, RECEIPT_TYPE, RECORD_TYPE, Receipt,
    SEEN_FIELD, THREAD_FIELD, THREAD_TYPE, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE, WAIT_TYPE, Want, detail_record, fit,
    live_record, receipt_record, thread_record, to_json, wait_record,
};
use ide_core::clock::now_ms_f64 as now_ms;
use ide_core::pool::draining;
use ide_server_agents::sessions;

use super::Host;
use super::commands::{self, Handled};
use super::companion::{Identity, Wake};
use super::ids::Ids;
use super::prompt_lines::Again;
use super::run_once::Begun;
use super::store::Store;
use super::store::{Cadence, Error, Found, Save};
use super::threads::thread_view;
use super::{images, names, snapshot};

/// How long the bridge waits before it looks again whether iCloud is ready.
const NOT_READY_LOOK: Duration = Duration::from_secs(5);
/// How long it waits after a round that failed for another reason.
const FAILED_WAIT: Duration = Duration::from_secs(15);
/// Write the state record at least this often, so the iPhone keeps counting the server as there.
const HEARTBEAT_MS: f64 = 50_000.0;
/// The command field with its encrypted twin, as the iPhone writes either.
const COMMAND_KEYS: [&str; 3] = [COMMAND_FIELD, "commandSealed", SEEN_FIELD];

mod notices;
mod takeover;

/// How long changes gather before the round they wake.
const GATHER: Duration = Duration::from_millis(500);

/// How a thread for a command handed to a client starts; a test hands in one that fails.
type Spawner = fn(Box<dyn FnOnce() + Send>) -> std::io::Result<()>;

fn spawn(work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("server-cloud-forward".into())
        .spawn(work)
        .map(drop)
}

/// What the bridge keeps between rounds.
pub struct Bridge<S: Store> {
    cloud: S,
    ids: Ids,
    identity: Identity,
    /// Where a command handed to a client sends its answer.
    answers: Sender<Wake>,
    spawner: Spawner,
    record: String,
    cadence: Cadence,
    launched: f64,
    last_snapshot: String,
    published: f64,
    alive: f64,
    /// The JSON last written per thread record.
    threads: HashMap<String, String>,
    /// The iPhones in front and the threads they show, which alone are written.
    viewers: Viewers,
    /// The sessions an iPhone watched in the last round.
    watched: HashSet<String>,
    /// The sessions whose thread was last written with a request that waits.
    asking: HashSet<String>,
    /// The notices written of requests that wait, so each goes once.
    waits: HashSet<String>,
    /// The terminals the iPhone watches, until when, and the lines last written for each.
    live: HashMap<String, (f64, String)>,
    /// The details, receipts and notices written, with when, to delete once their lifetime ended.
    written: Vec<(String, f64)>,
    /// The snapshot before and how long each agent works, for the notices beyond a waiting request.
    notices: notices::Notices,
    /// The command records this round found, as against the commands only a presence record hints at.
    stored: HashSet<String>,
    /// The records an earlier run left were taken over (`takeover.rs`).
    taken_over: bool,
}

/// What one write of the threads saves.
#[derive(Default)]
struct Staged {
    /// The notices of requests that newly wait.
    waits: Vec<Save>,
    /// The thread records that changed.
    threads: Vec<Save>,
    /// The thread records of this round.
    current: HashSet<String>,
}

/// The most records one request saves; CloudKit refuses more than 400.
const MOST_RECORDS: usize = 400;
/// The most bytes one request saves, below CloudKit's 2 MB per request.
const MOST_BYTES: usize = 1_500_000;

/// `saves` in their order as requests within CloudKit's limits.
fn requests(saves: Vec<Save>) -> Vec<Vec<Save>> {
    let mut requests: Vec<Vec<Save>> = Vec::new();
    let mut bytes = 0;
    for save in saves {
        let more: usize = save.2.iter().filter_map(|(_, value)| value.text()).map(str::len).sum();
        match requests.last_mut() {
            Some(request) if request.len() < MOST_RECORDS && bytes + more <= MOST_BYTES => {
                bytes += more;
                request.push(save);
            }
            _ => {
                bytes = more;
                requests.push(vec![save]);
            }
        }
    }
    requests
}

/// The `Wait` record `name` of `request` in session `session`, an `Ask` with its buttons for a permission.
fn wait_save(name: String, title: String, session: &str, request: &ide_companion::Request) -> Save {
    let mut fields = vec![
        (WAIT_TITLE.to_owned(), Value::Text(title)),
        (WAIT_TEXT.to_owned(), Value::Text(request.title.clone())),
        (WAIT_SESSION.to_owned(), Value::Text(session.to_owned())),
    ];
    let Some((allow, deny)) = request.allow_and_deny() else {
        return (WAIT_TYPE.to_owned(), name, fields);
    };
    #[expect(clippy::cast_precision_loss, reason = "entry ids stay far below 2^53")]
    fields.push((ASK_ENTRY.to_owned(), Value::Number(request.entry as f64)));
    fields.push((ASK_ALLOW.to_owned(), Value::Text(allow)));
    fields.push((ASK_DENY.to_owned(), Value::Text(deny)));
    fields.push((ASK_TOKEN.to_owned(), Value::Text(request.token.clone())));
    (ASK_TYPE.to_owned(), name, fields)
}

/// Records whether the bridge writes, and tells the Mac apps when that changes: one that connected before the bridge
/// started has to stop writing itself, or the iPhone lists this Mac twice.
fn bridging(hub: &dyn Host, on: bool) {
    if hub.companion().set_bridging(on) {
        hub.connected().tell_windows(
            ide_wire::capability::PHONE,
            &ide_companion::wire::PhoneEvent::Bridge { on },
        );
    }
}

/// Runs rounds as long as the hub lives; a round starts early when `wakes` says something changed.
pub fn run<S: Store>(
    cloud: S,
    hub: &Weak<impl Host>,
    identity: Identity,
    (answers, wakes): (Sender<Wake>, Receiver<Wake>),
) {
    let mut bridge = Bridge::new(cloud, identity, answers);
    loop {
        let round = draining(|| {
            let hub = hub.upgrade()?;
            let on = bridge.cloud.ready() && bridge.allowed(&*hub);
            bridging(&*hub, on);
            Some(if on { bridge.round(&hub) } else { NOT_READY_LOOK })
        });
        let Some(wait) = round else { return };
        match wakes.recv_timeout(wait) {
            Ok(Wake::Answered { command, handled }) => {
                let written = draining(|| hub.upgrade().map(|hub| bridge.answered(&*hub, &command, *handled)));
                if let Some(Err(error)) = written {
                    eprintln!("ide-server: iCloud: an answer was not written: {error:?}");
                }
            }
            Ok(Wake::Changed) => {
                if let Some(hub) = hub.upgrade() {
                    hub.companion().change_heard();
                }
                std::thread::sleep(GATHER);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
        }
    }
}

impl<S: Store> Bridge<S> {
    pub fn new(cloud: S, identity: Identity, answers: Sender<Wake>) -> Bridge<S> {
        Bridge {
            cloud,
            record: format!("mac-{}", identity.prefix),
            ids: identity.ids(),
            identity,
            answers,
            spawner: spawn,
            cadence: Cadence::new(Duration::from_secs_f64(HERE_LIFETIME_MS / 1000.0)),
            launched: now_ms(),
            last_snapshot: String::new(),
            published: 0.0,
            alive: 0.0,
            threads: HashMap::new(),
            viewers: Viewers::default(),
            watched: HashSet::new(),
            asking: HashSet::new(),
            waits: HashSet::new(),
            live: HashMap::new(),
            written: Vec::new(),
            notices: notices::Notices::default(),
            stored: HashSet::new(),
            taken_over: false,
        }
    }

    /// Whether the user lets the iPhone see this machine, as its app said last.
    fn allowed(&mut self, hub: &dyn Host) -> bool {
        let allowed = hub.tabs().kept().companion.unwrap_or(false);
        if !allowed && !self.last_snapshot.is_empty() {
            // Turned off: this machine leaves the iPhone at once.
            match (self.cloud).delete_all(Priority::State, std::slice::from_ref(&self.record)) {
                Ok(()) => self.last_snapshot.clear(),
                Err(error) => {
                    ide_core::diag::report("ide-server: iCloud: taking this machine off", format!("{error:?}"))
                }
            }
        }
        allowed
    }

    /// One round; how long until the next.
    pub fn round(&mut self, hub: &Arc<impl Host>) -> Duration {
        match self.try_round(hub) {
            Ok(wait) => wait,
            Err(Error::Failed(why)) => {
                eprintln!("ide-server: iCloud: {why}");
                FAILED_WAIT
            }
        }
    }

    fn try_round(&mut self, held: &Arc<impl Host>) -> Result<Duration, Error> {
        let hub: &dyn Host = &**held;
        if let Err(error) = self.take_over() {
            eprintln!("ide-server: iCloud: the records of an earlier run were not taken over: {error:?}");
        }
        let found = self.cloud.query(Priority::Control, COMMAND_TYPE, &COMMAND_KEYS)?;
        let now = now_ms();
        let seen = presence(&found);
        let fresh = self.cadence.is_fresh(seen, now);
        self.look_who_watches(&found, now);
        let commands = self.commands(hub, found)?;
        // Without an answer from the agents' thread the commands wait for the next round.
        if let Some(agents) = sessions::running(hub.agents()).filter(|_| !commands.is_empty()) {
            for (record, command) in commands {
                // While a restart is decided the commands wait for the next round, here or on the next server.
                let Some(_admitted) = hub.try_enter() else { break };
                self.carry_out(held, &agents, &record, &command)?;
            }
        }
        if fresh && now - self.alive >= ALIVE_EVERY_MS {
            self.alive = now;
            let name = format!("{ALIVE_PREFIX}{}", self.ids.prefix);
            self.save(
                Priority::Control,
                COMMAND_TYPE,
                &name,
                vec![(SEEN_FIELD, Value::Number(now))],
            )?;
        }
        // No answer is no list of sessions: what the iPhone has of them stays for a round rather than going.
        if let Some(agents) = sessions::running(hub.agents()) {
            snapshot::prune(hub, &agents);
            snapshot::name_conversations(hub, &agents);
            self.publish(hub, &agents, now)?;
            self.write_threads(hub, &agents, &self.viewers.want(now))?;
        }
        self.write_live(hub, now)?;
        self.sweep(now)?;
        Ok(self.cadence.next(seen, now))
    }

    /// Takes in what the presence records of `found` say about who looks at this server's threads.
    fn look_who_watches(&mut self, found: &[Found], now: f64) {
        let mut here = Vec::new();
        for record in found.iter().filter(|record| record.name.starts_with(HERE_PREFIX)) {
            let hinted = text_of(record, COMMAND_FIELD)
                .map(ide_companion::commands)
                .unwrap_or_default();
            let seen = presence(std::slice::from_ref(record));
            (self.viewers).take(&record.name, seen, &hinted, &self.ids.prefix, now);
            here.push(record.name.clone());
        }
        self.viewers.keep_only(&here);
    }

    /// The commands of `found` and of the presence records' hints that are for this server and new, oldest first;
    /// one an earlier run may have answered already is looked up by its receipt first.
    fn commands(&mut self, hub: &dyn Host, found: Vec<Found>) -> Result<Vec<(String, Command)>, Error> {
        let mut commands: Vec<(String, Command)> = Vec::new();
        self.stored.clear();
        for record in found {
            if !record.name.starts_with(HERE_PREFIX) {
                self.stored.insert(record.name.clone());
            }
            let text = text_of(&record, COMMAND_FIELD);
            for command in text.map(ide_companion::commands).unwrap_or_default() {
                let fresh = !commands.iter().any(|(_, c)| c.id == command.id);
                if fresh && command.is_for(&self.ids.prefix) && !matches!(command.action, Action::Watch { .. }) {
                    commands.push((command.record(), command));
                }
            }
        }
        commands.sort_by(|(_, a), (_, b)| a.sent.total_cmp(&b.sent));
        let once = hub.companion().once();
        let earlier: Vec<String> = (commands.iter())
            .filter(|(_, c)| c.sent < self.launched + COMMAND_AHEAD_MS && !once.taken(&c.id))
            .map(|(_, c)| receipt_record(&c.id))
            .collect();
        if !earlier.is_empty() {
            let answered: HashSet<String> = (self.cloud.lookup(Priority::Control, &earlier, &[RECEIPT_FIELD])?)
                .into_iter()
                .map(|found| found.name)
                .collect();
            let (old, new): (Vec<_>, Vec<_>) =
                (commands.into_iter()).partition(|(_, command)| answered.contains(&receipt_record(&command.id)));
            let old: Vec<String> = old.into_iter().map(|(record, _)| record).collect();
            self.cloud.delete_all(Priority::Control, &old)?;
            commands = new;
        }
        Ok(commands)
    }

    fn carry_out(
        &mut self,
        held: &Arc<impl Host>,
        agents: &[sessions::Agent],
        record: &str,
        command: &Command,
    ) -> Result<(), Error> {
        let hub: &dyn Host = &**held;
        let now = now_ms();
        // One command runs once, whichever way it came first.
        let sort = super::run_once::Sort::of(&command.action);
        match hub.companion().once().begin(&command.id, (command.sent, now), sort) {
            Begun::New => {}
            // Another way runs it, or the hub cannot keep it now: the record stays for the next round.
            Begun::Running => return Ok(()),
            Begun::Refused(why) => {
                eprintln!("ide-server: iCloud: a command waits for the next round: {why}");
                return Ok(());
            }
            Begun::Ended(handled, written) => {
                let unclear = matches!(*handled, Handled::Unclear(_));
                match super::prompt_lines::again(hub, &self.ids, command, *handled) {
                    Again::Run => {}
                    Again::Busy => return Ok(()),
                    Again::Answer(now) if written && (!unclear || matches!(*now, Handled::Unclear(_))) => {
                        // Sent again after its receipt, as by an app launched again: the record goes, or it would stay
                        // until the command expires and then be answered as too late.
                        if self.stored.contains(record) {
                            return self.cloud.delete_all(Priority::Control, &[record.to_owned()]);
                        }
                        return Ok(());
                    }
                    Again::Answer(now) => return self.answered(hub, &command.id, *now),
                }
            }
        }
        let (done, files) = if command.expired(now) {
            let late = splat_i18n::t("Der Befehl kam zu spät auf dem Server an.").to_owned();
            (Handled::Refused(late), Vec::new())
        } else {
            let Some(files) = self.images(record, &command.action) else {
                // A prompt runs only with all its images; this one waits for the next round.
                hub.companion().once().drop_it(&command.id);
                return Ok(());
            };
            let done = if images::complete(&command.action, &files) {
                let attachments = images::attachments(&command.action, files.clone());
                let sent = attachments.clone();
                // Nothing in the record proves which device wrote it, so none is named.
                let by = commands::By {
                    key: Some(&command.id),
                    actor: ide_thread::actor::Actor::of(ide_thread::actor::PHONE),
                    sent: Some(command.sent),
                    spoken: command.spoken,
                };
                let noted = (command.id.as_str(), &command.action, sent.as_slice());
                super::prompt_lines::noting(hub, &self.ids, agents, noted, || {
                    super::opened_by::noting(hub, &command.id, &command.action, || {
                        commands::carry_out_keyed(hub, &self.identity, agents, &command.action, attachments, &by)
                    })
                })
            } else {
                images::lost()
            };
            (done, files)
        };
        if let Handled::NotRun(why) = &done {
            // The server could not take it now; the record stays for the next round.
            eprintln!("ide-server: iCloud: a command waits for the next round: {why}");
            hub.companion().once().drop_it(&command.id);
            return Ok(());
        }
        if let Handled::Forward { connection, mut action } = done {
            images::carry(&mut action, &files);
            // The record stays until the Mac answered, so a command another round finds is not lost meanwhile.
            if let Err(error) = self.hand_on(held, &command.id, connection, action) {
                eprintln!("ide-server: iCloud: a command waits for the next round, no thread to hand it on: {error}");
                hub.companion().once().drop_it(&command.id);
            }
            return Ok(());
        }
        if let Action::Fetch(Want::Terminal { session }) = &command.action
            && matches!(done, Handled::Detail(_))
        {
            self.live.insert(session.clone(), (now + LIVE_WATCH_MS, String::new()));
        }
        hub.companion().once().end(&command.id, &done);
        self.answered(hub, &command.id, done)
    }

    /// Writes the receipt of command `id`, which ended as `done`, and deletes the command's record.
    fn answered(&mut self, hub: &dyn Host, id: &str, done: Handled) -> Result<(), Error> {
        self.answer(id, done)?;
        hub.companion().once().written(id);
        self.cloud
            .delete_all(Priority::Control, &[ide_companion::command_record(id)])
    }

    /// The files of the images a prompt's record holds as assets, which the record goes with once carried out; none
    /// for another command, `None` while the record cannot be read.
    fn images(&self, record: &str, action: &Action) -> Option<images::Files> {
        let fields = images::fields(action);
        if fields.is_empty() {
            return Some(Vec::new());
        }
        let keys: Vec<&str> = fields.iter().map(String::as_str).collect();
        match self.cloud.lookup(Priority::Control, &[record.to_owned()], &keys) {
            Ok(found) if !found.is_empty() => {
                images::from_record(found.into_iter().flat_map(|record| record.fields).collect())
            }
            Ok(_) => {
                eprintln!("ide-server: iCloud: the record of a prompt with images was not found");
                None
            }
            Err(error) => {
                eprintln!("ide-server: iCloud: the images of a prompt were not read: {error:?}");
                None
            }
        }
    }

    /// Hands command `id` to the Mac client of `connection` on a thread of its own, whose answer comes back through
    /// the bridge's wakes; a client can take minutes, as for a push.
    fn hand_on(
        &self,
        hub: &Arc<impl Host>,
        id: &str,
        connection: u64,
        action: ide_companion::Action,
    ) -> std::io::Result<()> {
        let (hub, identity, answers, command) = (
            Arc::clone(hub),
            self.identity.clone(),
            self.answers.clone(),
            id.to_owned(),
        );
        (self.spawner)(Box::new(move || {
            let handled = super::forward::forward(&*hub, &identity, connection, action, &command);
            hub.companion().once().end(&command, &handled);
            let _ = answers.send(Wake::Answered {
                command,
                handled: Box::new(handled),
            });
        }))
    }

    /// Writes the receipt of command `id`, after the detail it fetched in the same request.
    pub(super) fn answer(&mut self, id: &str, done: Handled) -> Result<(), Error> {
        let now = now_ms();
        let unclear = matches!(done, Handled::Unclear(_));
        let (outcome, detail, asset) = match done {
            Handled::Silent => return Ok(()),
            Handled::Done => (Outcome::Done, None, None),
            Handled::Detail(detail) => (Outcome::Done, Some(detail), None),
            Handled::DetailAsset(detail, file) => (Outcome::Done, Some(detail), Some(file)),
            Handled::Refused(why) | Handled::Unclear(why) | Handled::NotRun(why) => (Outcome::Refused(why), None, None),
            Handled::Forward { .. } => (
                Outcome::Refused(splat_i18n::t("Der Mac hat nicht geantwortet.").to_owned()),
                None,
                None,
            ),
        };
        let receipt = Receipt {
            command: id.to_owned(),
            outcome,
            at: millis(now),
            unclear,
        };
        let mut saves: Vec<Save> = Vec::new();
        let mut scratch = None;
        if let Some(detail) = detail {
            let brought = asset.is_some();
            let save = self.detail_save(&detail_record(id), &detail, asset, now);
            scratch = (save.2.iter()).find_map(|(_, value)| match value {
                Value::Asset(file) if !brought => Some(file.clone()),
                _ => None,
            });
            saves.push(save);
        }
        saves.push((
            RECEIPT_TYPE.to_owned(),
            receipt_record(id),
            vec![
                (RECEIPT_FIELD.to_owned(), sealed(to_json(&receipt))),
                (DETAIL_AT.to_owned(), Value::Number(now)),
            ],
        ));
        self.written
            .extend(saves.iter().map(|(_, name, _)| (name.clone(), now)));
        let saved = self.cloud.save_all(Priority::Control, &saves);
        if let Some(file) = scratch {
            let _ = std::fs::remove_file(file);
        }
        saved
    }

    /// Writes the state record when it changed or its heartbeat is due.
    fn publish(&mut self, hub: &dyn Host, agents: &[sessions::Agent], now: f64) -> Result<(), Error> {
        let shown = snapshot::snapshot(hub, agents, &self.identity);
        // What was not told goes out with the next round, and must not hold up the state till then.
        if let Err(error) = self.tell(hub, &shown, now) {
            eprintln!("ide-server: iCloud: the notices were not written: {error:?}");
        }
        let json = shown.to_json();
        if json == self.last_snapshot && now - self.published < HEARTBEAT_MS {
            return Ok(());
        }
        let record = self.record.clone();
        self.save(
            Priority::State,
            RECORD_TYPE,
            &record,
            vec![(FIELD, Value::Text(json.clone()))],
        )?;
        self.last_snapshot = json;
        self.published = now;
        Ok(())
    }

    /// Writes the threads that changed and that an iPhone looks at (`want`) or that wait for the user, a notice for
    /// each request that newly waits, and deletes those of sessions that ended; what a request wrote counts as written
    /// only once that request succeeded.
    fn write_threads(&mut self, hub: &dyn Host, agents: &[sessions::Agent], want: &viewers::Want) -> Result<(), Error> {
        self.renew_watched(hub, want);
        let mut staged = Staged::default();
        let mut asking = HashSet::new();
        let is_quiet = hub.keeps_quiet();
        for agent in agents {
            let session = names::of_agent(hub, &self.ids, agent, None);
            let waits = !agent.thread.pending_requests().is_empty();
            if waits {
                asking.insert(session.clone());
            }
            // A request answered since the last write has to leave the iPhone's copy too.
            if !waits && !self.asking.contains(&session) && !want.includes(&session) {
                staged.current.insert(thread_record(&session));
                continue;
            }
            let mut shown = thread_view(hub, &self.ids, agent);
            // A question still streaming in has no answers yet, and its notice would stay without its text.
            for request in shown.requests.iter().filter(|request| !request.choices.is_empty()) {
                let name = wait_record(&session, &request.token);
                if !is_quiet
                    && !self.waits.contains(&name)
                    && !staged.waits.iter().any(|(_, staged, _)| *staged == name)
                {
                    let title = format!("{} · {}", self.identity.name, shown.title);
                    staged.waits.push(wait_save(name, title, &session, request));
                }
            }
            let json = fit(&mut shown, super::companion::FIT_BYTES);
            self.stage_thread(
                &session,
                hub.companion().revisions().stamped_now(&session, &json),
                &mut staged,
            );
        }
        for (session, json) in super::saved::threads(hub, &self.ids, agents, want) {
            let Some(json) = json else {
                staged.current.insert(thread_record(&session));
                continue;
            };
            self.stage_thread(
                &session,
                hub.companion().revisions().stamped_now(&session, &json),
                &mut staged,
            );
        }
        let current = staged.current;
        for request in requests(staged.waits.into_iter().chain(staged.threads).collect()) {
            self.cloud.save_all(Priority::State, &request)?;
            self.count_as_written(request);
        }
        self.asking = asking;
        let ended: Vec<String> = self
            .threads
            .keys()
            .filter(|record| !current.contains(*record))
            .cloned()
            .collect();
        if !ended.is_empty() {
            self.cloud.delete_all(Priority::Bulk, &ended)?;
            self.threads.retain(|record, _| current.contains(record));
        }
        Ok(())
    }

    /// Has each session an iPhone newly watches written once with a new revision, as its record can be old or gone and
    /// the iPhone waits for one written since.
    fn renew_watched(&mut self, hub: &dyn Host, want: &viewers::Want) {
        let watched = match want {
            viewers::Want::Only(sessions) => sessions.clone(),
            viewers::Want::Nothing | viewers::Want::All => HashSet::new(),
        };
        for session in watched.difference(&self.watched) {
            hub.companion().revisions().renew(session);
        }
        self.watched = watched;
    }

    /// Notes the notices and thread records of `request`, which was saved.
    fn count_as_written(&mut self, request: Vec<Save>) {
        let now = now_ms();
        for (kind, name, fields) in request {
            if kind != THREAD_TYPE {
                self.written.push((name.clone(), now));
                self.waits.insert(name);
            } else if let Some(Value::Private { text, .. }) = fields.into_iter().next().map(|(_, value)| value) {
                self.threads.insert(name, text);
            }
        }
    }

    /// Counts session `session`'s thread record as current and has it saved when its JSON changed.
    fn stage_thread(&self, session: &str, json: String, staged: &mut Staged) {
        let record = thread_record(session);
        staged.current.insert(record.clone());
        if self.threads.get(&record) != Some(&json) {
            staged.threads.push((
                THREAD_TYPE.to_owned(),
                record,
                vec![(THREAD_FIELD.to_owned(), sealed(json))],
            ));
        }
    }

    /// Writes the last lines of each terminal the iPhone watches, when they changed; lines count as written only once
    /// the save succeeded.
    fn write_live(&mut self, hub: &dyn Host, now: f64) -> Result<(), Error> {
        self.live.retain(|_, (until, _)| *until > now);
        let mut changed: Vec<(String, String)> = Vec::new();
        let mut saves: Vec<Save> = Vec::new();
        for (session, (_, last)) in &self.live {
            let detail = super::terminal_tail::tail(hub, &self.ids, session).map(Detail::Text);
            let Some(detail) = detail else { continue };
            let json = to_json(&detail);
            if *last != json {
                saves.push(self.detail_save(&live_record(session), &detail, None, now));
                changed.push((session.clone(), json));
            }
        }
        if saves.is_empty() {
            return Ok(());
        }
        self.cloud.save_all(Priority::Watched, &saves)?;
        for (session, json) in changed {
            if let Some((_, last)) = self.live.get_mut(&session) {
                *last = json;
            }
        }
        Ok(())
    }

    /// Deletes the details, receipts and notices whose lifetime ended; those iCloud did not delete go with a later round.
    fn sweep(&mut self, now: f64) -> Result<(), Error> {
        let outlived = |at: f64| now - at > DETAIL_LIFETIME_MS;
        let old: Vec<String> = (self.written.iter())
            .filter(|(_, at)| outlived(*at))
            .map(|(name, _)| name.clone())
            .collect();
        if old.is_empty() {
            return Ok(());
        }
        self.cloud.delete_all(Priority::Bulk, &old)?;
        self.written.retain(|(_, at)| !outlived(*at));
        Ok(())
    }

    /// The detail record `name`: inline, or as an asset where the store takes files and the detail is too large or
    /// brings its file along.
    fn detail_save(&self, name: &str, detail: &Detail, asset: Option<std::path::PathBuf>, now: f64) -> Save {
        let json = to_json(detail);
        let mut fields = Vec::new();
        if self.cloud.takes_assets() && json.len() > ide_companion::DETAIL_INLINE_BYTES && asset.is_none() {
            let file = std::env::temp_dir().join(format!("server-detail-{name}.json"));
            match ide_core::atomic_write::write(&file, json.as_bytes()) {
                Ok(()) => fields.push((ide_companion::DETAIL_ASSET.to_owned(), Value::Asset(file))),
                Err(error) => ide_core::diag::report(
                    "server",
                    format!("cannot write a detail for the iPhone to {}: {error}", file.display()),
                ),
            }
        } else {
            fields.push((DETAIL_FIELD.to_owned(), sealed(json)));
            if let Some(file) = asset.filter(|_| self.cloud.takes_assets()) {
                fields.push((ide_companion::DETAIL_ASSET.to_owned(), Value::Asset(file)));
            }
        }
        fields.push((DETAIL_AT.to_owned(), Value::Number(now)));
        (DETAIL_TYPE.to_owned(), name.to_owned(), fields)
    }

    fn save(&self, priority: Priority, kind: &str, name: &str, fields: Vec<(&str, Value)>) -> Result<(), Error> {
        let fields = fields.into_iter().map(|(key, value)| (key.to_owned(), value)).collect();
        self.cloud
            .save_all(priority, &[(kind.to_owned(), name.to_owned(), fields)])
    }
}

/// When the iPhone was last in front, as the newest presence record says, in milliseconds since 1970.
fn presence(found: &[Found]) -> Option<f64> {
    (found.iter().filter(|record| record.name.starts_with(HERE_PREFIX)))
        .flat_map(|record| &record.fields)
        .filter_map(|(key, value)| match value {
            Value::Number(seen) if key == SEEN_FIELD => Some(*seen),
            _ => None,
        })
        .reduce(f64::max)
}

fn text_of<'a>(record: &'a Found, key: &str) -> Option<&'a str> {
    (record.fields.iter())
        .find(|(name, _)| name == key)
        .and_then(|(_, value)| value.text())
}

fn sealed(text: String) -> Value {
    Value::Private { text, sealed: true }
}

fn millis(ms: f64) -> u64 {
    if ms.is_finite() && ms > 0.0 {
        // The value is a time in milliseconds since 1970, far inside u64.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a positive time in milliseconds"
        )]
        let whole = ms as u64;
        whole
    } else {
        0
    }
}

#[cfg(test)]
mod tests;

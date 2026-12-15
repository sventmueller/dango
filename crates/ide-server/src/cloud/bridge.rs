//! One round of the bridge after another: read the commands and the iPhone's presence, carry out what is for this
//! server, then write its state, its threads, its answers and the terminals the iPhone watches. The round's end says
//! when the next starts: in 2 s while the iPhone is in front, else in 60 s (R131).

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::store::{Cadence, Error, Found, Save};
use ide_cloud::{Priority, Value};
use ide_companion::{
    ALIVE_EVERY_MS, ALIVE_PREFIX, ASK_ALLOW, ASK_DENY, ASK_ENTRY, ASK_TOKEN, ASK_TYPE, Action, COMMAND_AHEAD_MS,
    COMMAND_FIELD, COMMAND_LIFETIME_MS, COMMAND_TYPE, Command, DETAIL_AT, DETAIL_FIELD, DETAIL_LIFETIME_MS,
    DETAIL_TYPE, Detail, FIELD, HERE_LIFETIME_MS, HERE_PREFIX, LIVE_WATCH_MS, Outcome, RECEIPT_FIELD, RECEIPT_TYPE,
    RECORD_TYPE, Receipt, SEEN_FIELD, THREAD_BYTES, THREAD_FIELD, THREAD_TYPE, WAIT_SESSION, WAIT_TEXT, WAIT_TITLE,
    WAIT_TYPE, Want, detail_record, fit, from_json, live_record, receipt_record, thread_record, to_json, wait_record,
};

use super::carry::{self, Handled};
use super::state::{self, Ids};
use super::store::Store;
use super::{images, snapshot};
use crate::bridge::{Identity, Wake};
use crate::hub::Hub;

/// How long the bridge waits before it looks again whether iCloud is ready.
const NOT_READY_LOOK: Duration = Duration::from_secs(5);
/// How long it waits after a round that failed for another reason.
const FAILED_WAIT: Duration = Duration::from_secs(15);
/// Write the state record at least this often, so the iPhone keeps counting the server as there.
const HEARTBEAT_MS: f64 = 50_000.0;
/// The command field with its encrypted twin, as the iPhone writes either.
const COMMAND_KEYS: [&str; 3] = [COMMAND_FIELD, "commandSealed", SEEN_FIELD];

mod notices;

/// How long changes gather before the round they wake.
const GATHER: Duration = Duration::from_millis(500);

/// What the bridge keeps between rounds.
pub(super) struct Bridge<S: Store> {
    cloud: S,
    ids: Ids,
    identity: Identity,
    /// Where a command handed to a client sends its answer.
    answers: Sender<Wake>,
    record: String,
    cadence: Cadence,
    launched: f64,
    /// The commands carried out, by id, with when they were sent.
    done: HashMap<String, f64>,
    last_snapshot: String,
    published: f64,
    alive: f64,
    /// The JSON last written per thread record.
    threads: HashMap<String, String>,
    /// The notices written of requests that wait, so each goes once.
    waits: HashSet<String>,
    /// The terminals the iPhone watches, until when, and the lines last written for each.
    live: HashMap<String, (f64, String)>,
    /// The details, receipts and notices written, with when, to delete once their lifetime ended.
    written: Vec<(String, f64)>,
    /// The snapshot before and how long each agent works, for the notices beyond a waiting request.
    notices: notices::Notices,
}

/// The `Wait` record `name` of `request` in session `session`, an `Ask` with its buttons for a permission (E251).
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

pub(super) fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// Records whether the bridge writes, and tells the Mac apps when that changes: one that connected before the bridge
/// started has to stop writing itself, or the iPhone lists this Mac twice.
fn bridging(hub: &Hub, on: bool) {
    if hub.companion().set_bridging(on) {
        hub.tell_macs(&ide_wire::Event::CompanionBridge(on));
    }
}

/// Runs rounds as long as the hub lives; a round starts early when `wakes` says something changed.
pub(crate) fn run<S: Store>(
    cloud: S,
    hub: Weak<Hub>,
    identity: Identity,
    (answers, wakes): (Sender<Wake>, Receiver<Wake>),
) {
    let mut bridge = Bridge::new(cloud, identity, answers);
    loop {
        let wait = match hub.upgrade() {
            Some(hub) if bridge.cloud.ready() && bridge.allowed(&hub) => {
                bridging(&hub, true);
                bridge.round(&hub)
            }
            Some(hub) => {
                bridging(&hub, false);
                NOT_READY_LOOK
            }
            None => return,
        };
        match wakes.recv_timeout(wait) {
            Ok(Wake::Answered { command, handled }) => {
                if let Err(error) = bridge.answer(&command, *handled) {
                    eprintln!("ide-server: iCloud: an answer was not written: {error:?}");
                }
            }
            Ok(Wake::Changed) => std::thread::sleep(GATHER),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
        }
    }
}

impl<S: Store> Bridge<S> {
    fn new(cloud: S, identity: Identity, answers: Sender<Wake>) -> Bridge<S> {
        Bridge {
            cloud,
            record: format!("mac-{}", identity.prefix),
            ids: identity.ids(),
            identity,
            answers,
            cadence: Cadence::new(Duration::from_secs_f64(HERE_LIFETIME_MS / 1000.0)),
            launched: now_ms(),
            done: HashMap::new(),
            last_snapshot: String::new(),
            published: 0.0,
            alive: 0.0,
            threads: HashMap::new(),
            waits: HashSet::new(),
            live: HashMap::new(),
            written: Vec::new(),
            notices: notices::Notices::default(),
        }
    }

    /// Whether the user lets the iPhone see this machine, as its app said last.
    fn allowed(&mut self, hub: &Hub) -> bool {
        let allowed = hub.tabs().kept().companion.unwrap_or(false);
        if !allowed && !self.last_snapshot.is_empty() {
            // Turned off: this machine leaves the iPhone at once.
            if self
                .cloud
                .delete_all(Priority::State, std::slice::from_ref(&self.record))
                .is_ok()
            {
                self.last_snapshot.clear();
            }
        }
        allowed
    }

    /// One round; how long until the next.
    fn round(&mut self, hub: &Arc<Hub>) -> Duration {
        match self.try_round(hub) {
            Ok(wait) => wait,
            Err(Error::Failed(why)) => {
                eprintln!("ide-server: iCloud: {why}");
                FAILED_WAIT
            }
        }
    }

    fn try_round(&mut self, hub: &Arc<Hub>) -> Result<Duration, Error> {
        let found = self.cloud.query(Priority::Control, COMMAND_TYPE, &COMMAND_KEYS)?;
        let now = now_ms();
        let seen = presence(&found);
        let fresh = self.cadence.is_fresh(seen, now);
        let commands = self.commands(found, now)?;
        let agents = state::agents(hub);
        for (record, command) in commands {
            self.carry_out(hub, &agents, &record, &command)?;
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
        let agents = state::agents(hub);
        snapshot::prune(hub, &agents);
        snapshot::name_pending(hub, &agents);
        self.publish(hub, &agents, now)?;
        self.write_threads(hub, &agents)?;
        self.write_live(hub, now)?;
        self.sweep(now)?;
        Ok(self.cadence.next(seen, now))
    }

    /// The commands of `found` and of the presence records' hints that are for this server and new, oldest first;
    /// one an earlier run may have answered already is looked up by its receipt first.
    fn commands(&mut self, found: Vec<Found>, now: f64) -> Result<Vec<(String, Command)>, Error> {
        let mut commands: Vec<(String, Command)> = Vec::new();
        for record in found {
            let text = text_of(&record, COMMAND_FIELD);
            let carried: Vec<Command> = if record.name.starts_with(HERE_PREFIX) {
                text.map(ide_companion::hinted).unwrap_or_default()
            } else {
                text.and_then(from_json::<Command>).into_iter().collect()
            };
            for command in carried {
                let fresh = !self.done.contains_key(&command.id) && !commands.iter().any(|(_, c)| c.id == command.id);
                if fresh && command.is_for(&self.ids.prefix) && !matches!(command.action, Action::Watch { .. }) {
                    commands.push((command.record(), command));
                }
            }
        }
        commands.sort_by(|(_, a), (_, b)| a.sent.total_cmp(&b.sent));
        self.done.retain(|_, sent| now - *sent <= COMMAND_LIFETIME_MS);
        let earlier: Vec<String> = (commands.iter())
            .filter(|(_, c)| c.sent < self.launched + COMMAND_AHEAD_MS)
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
        hub: &Arc<Hub>,
        agents: &[state::Agent],
        record: &str,
        command: &Command,
    ) -> Result<(), Error> {
        let now = now_ms();
        self.done.insert(command.id.clone(), command.sent);
        let files = self.images(record, &command.action);
        let done = if command.expired(now) {
            Handled::Refused(splat_i18n::t("Der Befehl kam zu spät auf dem Server an.").to_owned())
        } else {
            let attachments = images::attachments(&command.action, files.clone());
            carry::carry_out(hub, &self.identity, agents, &command.action, attachments)
        };
        if let Handled::Forward { connection, mut action } = done {
            images::carry(&mut action, &files);
            self.hand_on(hub, &command.id, connection, action);
            return self.cloud.delete_all(Priority::Control, &[record.to_owned()]);
        }
        if let Action::Fetch(Want::Terminal { session }) = &command.action
            && matches!(done, Handled::Detail(_))
        {
            self.live.insert(session.clone(), (now + LIVE_WATCH_MS, String::new()));
        }
        self.answer(&command.id, done)?;
        self.cloud.delete_all(Priority::Control, &[record.to_owned()])
    }

    /// The files of the images a prompt's record holds as assets, which the record goes with once carried out; none
    /// for another command or when they cannot be read, so the prompt goes without them.
    fn images(&self, record: &str, action: &Action) -> images::Files {
        let fields = images::fields(action);
        if fields.is_empty() {
            return Vec::new();
        }
        let keys: Vec<&str> = fields.iter().map(String::as_str).collect();
        match self.cloud.lookup(Priority::Control, &[record.to_owned()], &keys) {
            Ok(found) => images::from_record(found.into_iter().flat_map(|record| record.fields).collect()),
            Err(error) => {
                eprintln!("ide-server: iCloud: the images of a prompt were not read: {error:?}");
                Vec::new()
            }
        }
    }

    /// Hands command `id` to the Mac client of `connection` on a thread of its own, whose answer comes back through
    /// the bridge's wakes; a client can take minutes, as for a push.
    fn hand_on(&self, hub: &Arc<Hub>, id: &str, connection: u64, action: ide_companion::Action) {
        let (hub, identity, answers, command) = (
            Arc::clone(hub),
            self.identity.clone(),
            self.answers.clone(),
            id.to_owned(),
        );
        let spawned = std::thread::Builder::new()
            .name("server-cloud-forward".into())
            .spawn(move || {
                let handled = crate::bridge::forward(&hub, &identity, connection, action);
                let _ = answers.send(Wake::Answered {
                    command,
                    handled: Box::new(handled),
                });
            });
        if let Err(error) = spawned {
            eprintln!("ide-server: no thread to hand a command on: {error}");
        }
    }

    /// Writes the receipt of command `id`, after the detail it fetched in the same request.
    pub(super) fn answer(&mut self, id: &str, done: Handled) -> Result<(), Error> {
        let now = now_ms();
        let (outcome, detail, asset) = match done {
            Handled::Silent => return Ok(()),
            Handled::Done => (Outcome::Done, None, None),
            Handled::Detail(detail) => (Outcome::Done, Some(detail), None),
            Handled::DetailAsset(detail, file) => (Outcome::Done, Some(detail), Some(file)),
            Handled::Refused(why) => (Outcome::Refused(why), None, None),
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
        };
        let mut saves: Vec<Save> = Vec::new();
        if let Some(detail) = detail {
            saves.push(self.detail_save(&detail_record(id), &detail, asset, now));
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
        self.cloud.save_all(Priority::Control, &saves)
    }

    /// Writes the state record when it changed or its heartbeat is due.
    fn publish(&mut self, hub: &Hub, agents: &[state::Agent], now: f64) -> Result<(), Error> {
        let shown = snapshot::snapshot(hub, agents, &self.identity);
        self.tell(hub, &shown, now)?;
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

    /// Writes the threads that changed, a notice for each request that newly waits, and deletes those of sessions
    /// that ended.
    fn write_threads(&mut self, hub: &Hub, agents: &[state::Agent]) -> Result<(), Error> {
        let mut saves: Vec<Save> = Vec::new();
        let mut current = HashSet::new();
        for agent in agents {
            let session = self.ids.agent(agent.id);
            let mut shown = crate::bridge::thread_view(hub, &self.ids, agent);
            // A question still streaming in has no answers yet, and its notice would stay without its text.
            for request in shown.requests.iter().filter(|request| !request.choices.is_empty()) {
                let name = wait_record(&session, &request.token);
                if self.waits.insert(name.clone()) {
                    self.written.push((name.clone(), now_ms()));
                    let title = format!("{} · {}", self.identity.name, shown.title);
                    saves.push(wait_save(name, title, &session, request));
                }
            }
            let json = fit(&mut shown, THREAD_BYTES);
            self.stage_thread(&session, json, &mut current, &mut saves);
        }
        for (session, json) in hub.companion().saved().threads(hub, &self.ids, agents) {
            self.stage_thread(&session, json, &mut current, &mut saves);
        }
        if !saves.is_empty() {
            self.cloud.save_all(Priority::State, &saves)?;
        }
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

    /// Counts session `session`'s thread record as current and has it saved when its JSON changed.
    fn stage_thread(&mut self, session: &str, json: String, current: &mut HashSet<String>, saves: &mut Vec<Save>) {
        let record = thread_record(session);
        current.insert(record.clone());
        if self.threads.get(&record) != Some(&json) {
            saves.push((
                THREAD_TYPE.to_owned(),
                record.clone(),
                vec![(THREAD_FIELD.to_owned(), sealed(json.clone()))],
            ));
            self.threads.insert(record, json);
        }
    }

    /// Writes the last lines of each terminal the iPhone watches, when they changed.
    fn write_live(&mut self, hub: &Hub, now: f64) -> Result<(), Error> {
        self.live.retain(|_, (until, _)| *until > now);
        let mut changed: Vec<(String, Detail)> = Vec::new();
        for (session, (_, last)) in &mut self.live {
            let detail = carry::tail(hub, &self.ids, session).map(Detail::Text);
            let Some(detail) = detail else { continue };
            let json = to_json(&detail);
            if *last != json {
                changed.push((live_record(session), detail));
                *last = json;
            }
        }
        let saves: Vec<Save> = (changed.iter())
            .map(|(record, detail)| self.detail_save(record, detail, None, now))
            .collect();
        if saves.is_empty() {
            return Ok(());
        }
        self.cloud.save_all(Priority::Watched, &saves)
    }

    /// Deletes the details, receipts and notices whose lifetime ended.
    fn sweep(&mut self, now: f64) -> Result<(), Error> {
        let (old, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.written)
            .into_iter()
            .partition(|(_, at)| now - at > DETAIL_LIFETIME_MS);
        self.written = kept;
        let old: Vec<String> = old.into_iter().map(|(name, _)| name).collect();
        if old.is_empty() {
            return Ok(());
        }
        self.cloud.delete_all(Priority::Bulk, &old)
    }

    /// The detail record `name`: inline, or as an asset where the store takes files and the detail is too large or
    /// brings its file along.
    fn detail_save(&self, name: &str, detail: &Detail, asset: Option<std::path::PathBuf>, now: f64) -> Save {
        let json = to_json(detail);
        let mut fields = Vec::new();
        if self.cloud.takes_assets() && json.len() > ide_companion::DETAIL_INLINE_BYTES && asset.is_none() {
            let file = std::env::temp_dir().join(format!("server-detail-{name}.json"));
            if ide_core::atomic_write::write(&file, json.as_bytes()).is_ok() {
                fields.push((ide_companion::DETAIL_ASSET.to_owned(), Value::Asset(file)));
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

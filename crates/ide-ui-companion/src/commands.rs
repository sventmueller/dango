//! The commands the iPhone sends this Mac as `Command` records (E241, E245): read on a push, at launch and every
//! 30 seconds, carried out here on the main thread once each and then deleted. Commands for other Macs stay for
//! them; one that waited longer than its lifetime is refused and deleted. A prompt's images are read from its record
//! only when it is carried out.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use ide_cloud::{Push, Value};
use ide_companion::{
    ALIVE_EVERY_MS, ALIVE_PREFIX, Action, COMMAND_AHEAD_MS, COMMAND_FIELD, COMMAND_TYPE, Command, HERE_LIFETIME_MS,
    HERE_PREFIX, RECEIPT_FIELD, SEEN_FIELD, from_json, receipt_record,
};
use ide_core::explain::Explained;
use ide_core::main_thread::{main_after, main_soon};
use ide_thread::Attachment;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

use splat_i18n::t;

use super::answer::{Answer, Failed};
use ide_ui_common::workspace_host::{Tabs, Trust, Workspace};

mod images;
mod ran;
mod reply;
mod taking;

pub(crate) use images::carried;

use crate::snapshot::{agent_session, workspace_id};
use crate::viewers::{Viewers, Want, is_watch};
use crate::{Back, State, host};

/// How often the Mac reads the commands that wait, in case a push did not come.
const POLL: Duration = Duration::from_secs(30);

/// What this Mac knows of the iPhone's commands and who sends them.
#[derive(Default)]
pub(super) struct Commands {
    /// The commands taken, so that one read again runs once and is answered as it ended.
    ran: RefCell<ran::Ran>,
    /// Whether a test keeps a lasting command on the calling thread before it runs, where no run loop hands the
    /// disk lane's answer back.
    #[cfg(test)]
    pub(crate) keeps_at_once: Cell<bool>,
    /// When a prompt whose images could not be read is tried again.
    backoff: RefCell<images::Backoff>,
    /// When the iPhone app was last seen in front or a command last arrived, in milliseconds since 1970.
    seen: Cell<f64>,
    /// When the poll last read the commands, in milliseconds since 1970.
    read: Cell<f64>,
    /// The presence records of the iPhones the last query found, which carry the command each sent last.
    here: RefCell<Vec<String>>,
    /// Whether a read of the presence records is under way.
    hinting: Cell<bool>,
    /// When this Mac last wrote that the app answers, in milliseconds since 1970 (E261).
    alive: Cell<f64>,
    /// When the app launched, in milliseconds since 1970; a presence record's older command is left to the query, as
    /// one carried out before the launch would run again.
    launched: Cell<f64>,
    /// Whether an iPhone wrote a command into an encrypted twin, so that it reads them too and this Mac writes its own
    /// there (E272).
    sealed: Cell<bool>,
    /// The iPhones in front and the sessions they watch (E276, E277).
    viewers: RefCell<Viewers>,
    /// Whether the poll runs, so that turning the link on again starts no second one.
    polling: Cell<bool>,
    /// The poll's round; a round that is no longer the current one ends, as when the iPhone came to the front while
    /// the poll waited for its slow tick.
    tick: Cell<u64>,
    /// Whether a query of the commands is under way, and whether another was asked for meanwhile.
    reading: Cell<bool>,
    reread: Cell<bool>,
    /// What keeps App Nap from slowing the poll's timers while the iPhone app is in front.
    activity: crate::awake::Awake,
    /// The threads the iPhone's commands opened, by thread id (E417).
    born: RefCell<ide_companion::Born>,
}

impl Commands {
    /// The iPhone command that opened the thread with id `thread`, while the iPhone may still wait for it.
    pub(crate) fn opened_by(&self, thread: &str) -> Option<String> {
        self.born.borrow().command(thread, millis_now())
    }
}

/// How often the Mac reads the iPhones' presence records while the app is in front there; unlike a query, such a read
/// sees a command as soon as it is saved.
const POLL_OFTEN: Duration = Duration::from_millis(500);

/// How often the Mac reads the iPhones' presence records while none is in front there, so that it notices within
/// seconds when one comes to the front, which a query every [`POLL`] would take half a minute for.
const HINT_IDLE: Duration = Duration::from_secs(5);

/// How long after an iPhone was last in front the Mac stops reading the presence records between two queries (E280).
const HINT_STALE_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// How often the Mac queries the commands while the iPhone app is in front, since macOS holds a silent push back to a
/// few an hour and a presence record carries only the command sent last.
const QUERY_OFTEN: Duration = Duration::from_secs(1);

/// Starts receiving commands as the app launched: subscribes to them, registers for pushes, reads those that wait
/// and every 30 seconds again.
pub(crate) fn launched(cx: &State, mtm: MainThreadMarker) {
    let Some(link) = cx.link() else {
        return;
    };
    cx.commands.launched.set(millis_now());
    NSApplication::sharedApplication(mtm).registerForRemoteNotifications();
    let id = format!("commands-{}", link.prefix);
    link.cloud.subscribe(&id, COMMAND_TYPE, Push::Silent, |done| {
        if let Err(why) = done {
            ide_core::diag::report("subscribing to the iPhone's commands", why);
        }
    });
    super::threads::sweep(link);
    super::answer::sweep(cx);
    if !cx.commands.polling.replace(true) {
        restart(cx);
    }
}

/// Starts a new round of the poll at once, ending the one that waits.
fn restart(cx: &State) {
    let tick = cx.commands.tick.get().wrapping_add(1);
    cx.commands.tick.set(tick);
    main_soon(move || poll(Back, tick));
}

/// A tick of the poll's round `tick`: every [`POLL_OFTEN`] while the iPhone app is in front, else every
/// [`HINT_IDLE`], each on its own clock, so a read under way delays no tick.
fn poll(back: Back, tick: u64) {
    let next = back.with(|cx| {
        let commands = &cx.commands;
        if commands.tick.get() != tick {
            return None;
        }
        if cx.link().is_none() {
            commands.polling.set(false);
            hold_awake(commands, false);
            return None;
        }
        super::heartbeat(cx);
        let now = millis_now();
        let often = often(commands, now);
        hold_awake(commands, often);
        if often && now - commands.alive.get() >= ALIVE_EVERY_MS {
            commands.alive.set(now);
            alive(cx, now);
        }
        let (due, every) = if often {
            (QUERY_OFTEN, POLL_OFTEN)
        } else {
            (POLL, HINT_IDLE)
        };
        // A tick that comes a little early still counts, so a read every few ticks does not slip by one.
        let slack = every.as_secs_f64() * 500.0;
        if now - commands.read.get() + slack >= due.as_secs_f64() * 1000.0 {
            commands.read.set(now);
            read(cx);
        } else if often || now - commands.seen.get() < HINT_STALE_MS {
            hints(cx);
        }
        Some(every)
    });
    if let Some(every) = next.flatten() {
        main_after(every, move || poll(back, tick));
    }
}

/// Whether the iPhone app was in front or sent a command lately, at `now`.
fn often(commands: &Commands, now: f64) -> bool {
    now - commands.seen.get() < HERE_LIFETIME_MS
}

/// Notes that the iPhone app was seen at `seen`, and polls often at once when it was not before.
fn seen(cx: &State, seen: f64) {
    let commands = &cx.commands;
    let now = millis_now();
    let before = often(commands, now);
    commands.seen.set(commands.seen.get().max(seen));
    if !before && often(commands, now) {
        // Changes gathered for the longer window while no iPhone was in front go out now.
        super::publish(cx);
        if commands.polling.get() {
            restart(cx);
        }
    }
}

/// Holds App Nap off while `awake`, which would stretch the poll's timers to seconds in a Mac app in the background.
fn hold_awake(commands: &Commands, awake: bool) {
    commands.activity.set(awake, "Answering the iPhone");
}

fn millis_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// A push about record `record` arrived; a command's has the Mac read the commands that wait, a presence record's
/// too, as it says an iPhone came to the front or watches other threads.
pub fn pushed(record: &str) {
    latency(&format!("push {record}"));
    if (record.starts_with("cmd-") || record.starts_with(HERE_PREFIX))
        && let Some(host) = crate::host::installed()
    {
        read(&host.state());
    }
}

/// Queries the commands that wait; while a query is under way, one more follows it instead.
fn read(cx: &State) {
    let Some(link) = cx.link() else {
        return;
    };
    if cx.commands.reading.replace(true) {
        cx.commands.reread.set(true);
        return;
    }
    latency("query start");
    let back = crate::Back;
    link.cloud
        .query(COMMAND_TYPE, &[COMMAND_FIELD, SEEN_FIELD], move |found| match found {
            Ok(records) => {
                latency(&format!("query done {}", records.len()));
                let seen = (records.iter())
                    .filter(|(name, _)| name.starts_with(HERE_PREFIX))
                    .flat_map(|(_, fields)| fields)
                    .filter_map(|(key, value)| match value {
                        Value::Number(seen) if key == SEEN_FIELD => Some(*seen),
                        _ => None,
                    })
                    .fold(0.0, f64::max);
                let here: Vec<String> = (records.iter())
                    .filter(|(name, _)| name.starts_with(HERE_PREFIX))
                    .map(|(name, _)| name.clone())
                    .collect();
                let sealed = (records.iter())
                    .flat_map(|(_, fields)| fields)
                    .any(|(key, value)| key == COMMAND_FIELD && value.is_sealed());
                let presence: Vec<Presence> = (records.iter())
                    .filter(|(name, _)| name.starts_with(HERE_PREFIX))
                    .map(|(name, fields)| presence_of(name, fields))
                    .collect();
                let commands: Vec<(String, Option<Command>)> = records
                    .into_iter()
                    .map(|(name, fields)| {
                        let command = fields.into_iter().find_map(|(key, value)| match value {
                            value if key == COMMAND_FIELD => value.text().and_then(from_json::<Command>),
                            _ => None,
                        });
                        (name, command)
                    })
                    .collect();
                main_soon(move || {
                    back.with(|cx| {
                        cx.commands.viewers.borrow_mut().keep_only(&here);
                        *cx.commands.here.borrow_mut() = here;
                        take_presence(cx, presence);
                        note_sealed(cx, sealed);
                        read_done(cx);
                        self::seen(cx, seen);
                        carry_out_queried(cx, commands);
                    });
                });
            }
            Err(why) => {
                ide_core::diag::report("reading the iPhone's commands", why);
                main_soon(move || {
                    back.with(read_done);
                });
            }
        });
}

/// A presence record as read: its name, when its iPhone was last in front and the commands its hint carries.
type Presence = (String, Option<f64>, Vec<Command>);

fn presence_of(name: &str, fields: &[(String, Value)]) -> Presence {
    let seen = fields.iter().find_map(|(key, value)| match value {
        Value::Number(seen) if key == SEEN_FIELD => Some(*seen),
        _ => None,
    });
    let hinted = (fields.iter())
        .find(|(key, _)| key == COMMAND_FIELD)
        .and_then(|(_, value)| value.text())
        .map(ide_companion::hinted)
        .unwrap_or_default();
    (name.to_owned(), seen, hinted)
}

/// Takes in what the presence records say about who looks at this Mac; a change has the threads looked at again.
fn take_presence(cx: &State, presence: Vec<Presence>) {
    let Some(link) = cx.link() else {
        return;
    };
    let (mut changed, now) = (false, millis_now());
    {
        let mut viewers = cx.commands.viewers.borrow_mut();
        for (record, seen, hinted) in &presence {
            changed |= viewers.take(record, *seen, hinted, &link.prefix, now);
        }
    }
    if changed {
        super::threads::changed(cx);
    }
}

/// Which threads to write now.
pub(crate) fn want(cx: &State) -> Want {
    cx.commands.viewers.borrow().want(millis_now())
}

/// Whether an iPhone was in front lately.
pub(crate) fn in_front(cx: &State) -> bool {
    often(&cx.commands, millis_now())
}

fn note_sealed(cx: &State, sealed: bool) {
    if sealed {
        cx.commands.sealed.set(true);
    }
}

/// `text` as a field the iPhone reads, in its encrypted twin once an iPhone wrote there (E272).
pub(crate) fn private(cx: &State, text: String) -> Value {
    Value::Private {
        text,
        sealed: cx.commands.sealed.get(),
    }
}

fn read_done(cx: &State) {
    cx.commands.reading.set(false);
    if cx.commands.reread.replace(false) {
        read(cx);
    }
}

/// Writes that the app on this Mac answers as of `now`, which the iPhone shows and gives up waiting by (E261).
fn alive(cx: &State, now: f64) {
    let Some(link) = cx.link() else {
        return;
    };
    let fields = [(SEEN_FIELD, Value::Number(now))];
    link.cloud.save(
        COMMAND_TYPE,
        &format!("{ALIVE_PREFIX}{}", link.prefix),
        &fields,
        |done| {
            if let Err(why) = done {
                ide_core::diag::report("telling the iPhone that the app answers", why);
            }
        },
    );
}

/// Reads the iPhones' presence records and carries out the commands each sent last that are new since the launch.
fn hints(cx: &State) {
    let (Some(link), commands) = (cx.link(), &cx.commands) else {
        return;
    };
    let names = commands.here.borrow().clone();
    if names.is_empty() || commands.hinting.replace(true) {
        return;
    }
    let since = commands.launched.get();
    let back = crate::Back;
    link.cloud
        .fetch_all(&names, &[COMMAND_FIELD, SEEN_FIELD], move |found| {
            let records = match found {
                Ok(records) => records,
                Err(why) => {
                    ide_core::diag::report("reading the iPhone's presence", why);
                    Vec::new()
                }
            };
            let presence: Vec<Presence> = (records.iter())
                .map(|(name, fields)| presence_of(name, fields))
                .collect();
            let fields = records.into_iter().flat_map(|(_, fields)| fields);
            let mut seen = 0.0_f64;
            let mut sealed = false;
            let mut commands: Vec<(String, Option<Command>)> = Vec::new();
            for (key, value) in fields {
                match value {
                    Value::Number(at) if key == SEEN_FIELD => seen = seen.max(at),
                    value if key == COMMAND_FIELD => {
                        sealed |= value.is_sealed();
                        let now = millis_now();
                        let hinted = ide_companion::hinted(value.text().unwrap_or_default()).into_iter();
                        // An expired one stays in the presence record until the next command; the query refuses it.
                        let wanted = |c: &Command| c.sent >= since && !c.expired(now) && !is_watch(c);
                        for command in hinted.filter(wanted) {
                            commands.push((command.record(), Some(command)));
                        }
                    }
                    _ => {}
                }
            }
            main_soon(move || {
                back.with(|cx| {
                    cx.commands.hinting.set(false);
                    take_presence(cx, presence);
                    note_sealed(cx, sealed);
                    self::seen(cx, seen);
                    carry_out(cx, commands);
                });
            });
        });
}

/// Carries out the `commands` a query found, without those an earlier run of the app answered already: one sent
/// before the launch may have run then and kept its record, if deleting it failed.
fn carry_out_queried(cx: &State, commands: Vec<(String, Option<Command>)>) {
    let Some(link) = cx.link() else {
        return;
    };
    let receipts = earlier(
        &commands,
        &link.prefix,
        &cx.commands.ran.borrow(),
        cx.commands.launched.get(),
    );
    if receipts.is_empty() {
        return carry_out(cx, commands);
    }
    let back = crate::Back;
    let asked = receipts.clone();
    link.cloud.fetch_all(&receipts, &[RECEIPT_FIELD], move |found| {
        // Unsure whether they ran, the commands wait for the next read instead.
        let (answered, sure): (HashSet<String>, bool) = match found {
            Ok(records) => (records.into_iter().map(|(name, _)| name).collect(), true),
            Err(why) => {
                ide_core::diag::report("reading the answers to the iPhone's commands", why);
                (asked.into_iter().collect(), false)
            }
        };
        main_soon(move || {
            back.with(|cx| {
                let (gone, open): (Vec<_>, Vec<_>) = commands.into_iter().partition(|(_, command)| {
                    command
                        .as_ref()
                        .is_some_and(|c| answered.contains(&receipt_record(&c.id)))
                });
                for (record, _) in gone.into_iter().filter(|_| sure) {
                    delete(cx, &record);
                }
                carry_out(cx, open);
            });
        });
    });
}

/// The receipt records to look for before carrying out `commands` for the Mac `prefix` starts: of those not taken
/// yet that were sent before `launched`, or so shortly after it that the iPhone's clock may be ahead.
fn earlier(commands: &[(String, Option<Command>)], prefix: &str, ran: &ran::Ran, launched: f64) -> Vec<String> {
    (commands.iter())
        .filter_map(|(_, command)| command.as_ref())
        .filter(|c| c.is_for(prefix) && !ran.taken(&c.id) && c.sent < launched + COMMAND_AHEAD_MS)
        .map(|c| receipt_record(&c.id))
        .collect()
}

/// Carries out those of `commands` that are for this Mac and new, deleting each; one that ended already is answered
/// again as it ended (E412).
fn carry_out(cx: &State, commands: Vec<(String, Option<Command>)>) {
    let Some(link) = cx.link() else {
        return;
    };
    read_again(cx);
    let now = millis_now();
    for (record, command) in commands {
        let Some(command) = command.filter(|c| c.is_for(&link.prefix)) else {
            continue;
        };
        if cx.commands.backoff.borrow().waits(&command.id, now) {
            continue;
        }
        let begun = cx.commands.ran.borrow_mut().begin(&command, now);
        match begun {
            ran::Begun::New => {}
            ran::Begun::Busy => continue,
            ran::Begun::Ended(result) => {
                Answer::new(&command.id).finish(result);
                delete(cx, &record);
                continue;
            }
            ran::Begun::Read => {
                delete(cx, &record);
                continue;
            }
            ran::Begun::Reconcile(noted) => {
                taking::reconcile(cx, &link.prefix, record, command, &noted);
                continue;
            }
        }
        taking::take(cx, &link.prefix, record, command, now);
    }
}

/// Reads the commands file again where it could not be read before; the lasting commands wait in iCloud until it can.
fn read_again(cx: &State) {
    let Some(file) = cx.commands.ran.borrow_mut().take_blind() else {
        return;
    };
    let again = file.clone();
    let queued = ide_core::lane::DISK.try_run(move || {
        let kept = KeptCommands::read(file);
        crate::on_main(move |cx| keep_ran_in(cx, kept));
    });
    if queued.is_err() {
        let unread = KeptCommands(again, ran::Read::Unreadable);
        keep_ran_in(cx, unread);
    }
}

/// Writes the commands taken to their file on the disk lane, when `changed`; a later write holds all an earlier one
/// would.
fn keep_ran(cx: &State, changed: bool) {
    let Some((file, kept)) = changed.then(|| cx.commands.ran.borrow().to_keep()).flatten() else {
        return;
    };
    let queued = ide_core::lane::DISK.try_run(move || {
        if let Err(error) = ide_core::atomic_write::write_json(&file, &kept) {
            ide_core::diag::report("keeping the commands this Mac took", &error);
        }
    });
    if queued.is_err() {
        ide_core::diag::report("keeping the commands this Mac took", "the disk lane is full");
    }
}

/// Records that command `id` of the iPhone ended with `result`.
pub(crate) fn ended(cx: &State, id: &str, result: &Result<(), Failed>) {
    let changed = cx.commands.ran.borrow_mut().end(id, result, millis_now());
    keep_ran(cx, changed);
}

/// The file that keeps the commands an instance took, with what it held when the instance was reserved.
pub(crate) struct KeptCommands(std::path::PathBuf, ran::Read);

impl KeptCommands {
    /// Those `file` keeps; blocks for the disk.
    fn read(file: std::path::PathBuf) -> KeptCommands {
        let read = ran::read(&file, millis_now());
        KeptCommands(file, read)
    }
}

/// Keeps the commands taken in the file of `kept` from now on, with those it held; one that ran when the app quit is
/// answered unclear now (E412).
pub(crate) fn keep_ran_in(cx: &State, kept: KeptCommands) {
    let KeptCommands(file, read) = kept;
    let owed = cx.commands.ran.borrow_mut().keep_in(file, read, millis_now());
    keep_ran(cx, true);
    for id in owed {
        Answer::new(&id).finish(Err(Failed::Unclear(ran::unknown())));
    }
}

/// The commands file of the instance numbered `slot` in `dir`, and what it holds; on the disk lane.
pub(crate) fn read_ran(dir: &std::path::Path, slot: u32) -> KeptCommands {
    KeptCommands::read(ran::file_in(dir, slot))
}

/// How large the latency log grows before it starts anew, keeping one older log.
const LATENCY_LOG_BYTES: u64 = 1024 * 1024;

/// Appends `what` with the time to the log that measures the way from the iPhone and back, on the disk lane; a line
/// that finds the lane full is dropped. A release build keeps none.
pub fn latency(what: &str) {
    if !cfg!(any(debug_assertions, feature = "selftest")) {
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let line = format!("{now} {what}");
    let log = std::env::temp_dir().join(format!("{}-latency.log", ide_core::identity::identity().bundle_id));
    let _ = ide_core::lane::DISK.try_run(move || {
        let _ = ide_core::log_file::append(&log, &line, LATENCY_LOG_BYTES);
    });
}

fn delete(cx: &State, record: &str) {
    let Some(link) = cx.link() else {
        return;
    };
    link.cloud.delete(record, |done| {
        if let Err(why) = done {
            ide_core::diag::report("removing a command of the iPhone", why);
        }
    });
}

/// Sends the iPhone's `text` with `attachments` to `tab`, answering once the session said whether it went out (E408,
/// E430).
fn prompt(tab: &ide_ui_agent::AgentTab, text: &str, attachments: Vec<Attachment>, answer: Answer) {
    let command = answer.command().map(str::to_owned);
    ide_ui_agent::send_remote_then(tab, text, attachments, command.as_deref(), move |sent| {
        answer.finish(sent.map_err(Failed::from));
    });
}

pub(crate) fn execute(cx: &State, prefix: &str, action: &Action, attachments: Vec<Attachment>, answer: Answer) {
    let gone = || Explained(t("Den Thread gibt es auf dem Mac nicht mehr.").to_owned());
    match action {
        Action::Prompt { session, text, .. } => match find_tab(cx, prefix, session) {
            Some((_, tab)) => prompt(&tab, text, attachments, answer),
            None => answer.finish(Err(Failed::Refused(gone()))),
        },
        Action::Answer {
            session,
            entry,
            token,
            choice,
            text,
            answers,
        } => {
            let asked = reply::Asked {
                session,
                entry: *entry,
                token,
                choice,
                text: text.as_deref(),
                answers,
            };
            reply::answer(cx, prefix, &asked, answer);
        }
        Action::Stop { session } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            if let Some(tab) = &tab {
                tab.stop_turn(ide_ui_agent::Stop::Remote);
            }
            answer.done(tab.map(|_| ()).ok_or_else(gone));
        }
        Action::StopTask { session, task } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            if let Some(tab) = &tab {
                tab.stop_task(task);
            }
            answer.done(tab.map(|_| ()).ok_or_else(gone));
        }
        Action::Configure { session, model, effort } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            if let Some(tab) = &tab {
                ide_ui_agent::configure(tab, model.as_deref(), effort.as_deref());
            }
            answer.done(tab.map(|_| ()).ok_or_else(gone));
        }
        Action::SetMode { session, mode } => {
            let tab = find_tab(cx, prefix, session).map(|(_, tab)| tab);
            answer.done(match &tab {
                Some(tab) => ide_ui_agent::set_mode(tab, mode).map_err(|why| Explained(why.to_owned())),
                None => Err(gone()),
            });
        }
        Action::NewThread {
            workspace,
            agent,
            prompt,
            ..
        } => {
            let first = (prompt.as_deref().unwrap_or_default(), attachments);
            let made = new_thread(cx, prefix, workspace, agent, first, answer.command());
            answer.done(made);
        }
        Action::Fetch(want) => super::fetch::fetch(cx, prefix, want, answer),
        #[cfg(feature = "checkpoints")]
        Action::Restore {
            session,
            checkpoint,
            head,
        } => super::changes::restore(cx, prefix, session, checkpoint, head, answer),
        Action::Commit {
            workspace,
            message,
            head,
        } => super::git::commit(cx, prefix, workspace, message, head, answer),
        Action::Push { workspace, head } => super::git::push(cx, prefix, workspace, head, answer),
        Action::Interrupt { session } => super::terminal::interrupt(cx, prefix, session, answer),
        Action::Close { session } => {
            close(cx, prefix, session);
            answer.done(Ok(()));
        }
        Action::CreateFile { workspace, path, text } => super::files::create(cx, prefix, workspace, path, text, answer),
        Action::SaveFile {
            workspace,
            path,
            text,
            revision,
        } => super::files::save(cx, prefix, workspace, path, (text, revision), answer),
        Action::NewTerminal { workspace, command } => {
            super::terminal::open(cx, prefix, workspace, command.as_deref(), answer);
        }
        Action::TypeLine { session, text, running } => {
            super::terminal::type_line(cx, prefix, session, text, running.as_deref(), answer);
        }
        // It only says what an iPhone watches, which its presence record already told; there is nothing to answer.
        Action::Watch { .. } => {}
        Action::UseAccount { agent, account, .. } => super::accounts::use_account(agent, account, answer),
        Action::ReadUsage { .. } => super::accounts::read_usage(answer),
        other => host().act(prefix, other, answer),
    }
}

/// Closes the terminal or agent thread the iPhone knows as `session`; one already gone counts as closed.
fn close(cx: &State, prefix: &str, session: &str) {
    let terminal = super::terminal::find(cx, prefix, session).map(|(workspace, tab, _)| (workspace, tab));
    let found = terminal.or_else(|| {
        let (workspace, tab) = find_tab(cx, prefix, session)?;
        Some((workspace, tab.tab()?))
    });
    if let Some((workspace, tab)) = found {
        workspace.close_tab(tab);
    }
}

/// Opens a thread of `agent` in `workspace` and sends it `prompt` with `images`, only in a trusted folder (E22).
fn new_thread(
    cx: &State,
    prefix: &str,
    workspace: &str,
    agent: &str,
    (prompt, images): (&str, Vec<Attachment>),
    command: Option<&str>,
) -> Result<(), Explained> {
    let workspace = find_workspace(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
    if !runs(workspace) {
        return Err(Explained(not_trusted().to_owned()));
    }
    let tab = ide_ui_agent::open_agent(&workspace, ide_ui_agent::Agent::of_thread(agent), None)
        .ok_or_else(|| Explained(t("Der Mac konnte den Thread nicht öffnen.").to_owned()))?;
    if let Some(command) = command {
        let thread = tab.view_snapshot().id().to_string();
        cx.commands.born.borrow_mut().note(&thread, command, millis_now());
    }
    if !prompt.trim().is_empty() || !images.is_empty() {
        ide_ui_agent::send_remote_then(&tab, prompt, images, command, |sent| {
            if let Err(why) = sent {
                ide_core::diag::report("sending the first prompt of a thread from the iPhone", why.why());
            }
        });
    }
    Ok(())
}

/// Carries out `action` as if this Mac's iPhone with ids starting `prefix` had sent it, and gives the answers.
#[cfg(feature = "selftest")]
pub fn carry_out_here(prefix: &str, action: &Action) -> Vec<String> {
    let cx = crate::state();
    execute(&cx, prefix, action, Vec::new(), Answer::new("selftest"));
    crate::answer::take_heard()
}

/// Why a command about a workspace found none.
pub fn no_workspace() -> &'static str {
    t("Der Arbeitsbereich ist auf dem Mac nicht mehr offen.")
}

/// Whether a new thread or terminal may start in `workspace` and its terminals take lines.
pub(crate) fn runs(workspace: Workspace) -> bool {
    workspace.is_trusted() || host().runs_untrusted()
}

/// Why a command that runs something in a workspace was refused.
pub fn not_trusted() -> &'static str {
    t("Dem Ordner ist auf dem Mac noch nicht vertraut.")
}

/// The open workspace the iPhone knows as `workspace`.
pub fn find_workspace(cx: &State, prefix: &str, workspace: &str) -> Option<Workspace> {
    host()
        .workspaces()
        .into_iter()
        .find(|w| workspace_id(cx, prefix, *w) == workspace)
}

/// The agent tab the iPhone knows as `session`, with its workspace.
pub fn find_tab(cx: &State, prefix: &str, session: &str) -> Option<(Workspace, Rc<ide_ui_agent::AgentTab>)> {
    host().workspaces().into_iter().find_map(|workspace| {
        let id = workspace_id(cx, prefix, workspace);
        ide_ui_agent::of_workspace(&workspace)
            .into_iter()
            .find(|tab| agent_session(&id, tab).as_deref() == Some(session))
            .map(|tab| (workspace, tab))
    })
}

#[cfg(test)]
mod tests;

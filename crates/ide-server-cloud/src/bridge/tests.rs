use super::*;
use crate::testing::Server;

mod requests;

fn found(name: &str, fields: Fields) -> Found {
    Found {
        name: name.to_owned(),
        kind: COMMAND_TYPE.to_owned(),
        modified: None,
        fields,
    }
}

use ide_cloud::Fields;

#[test]
fn the_newest_presence_record_says_when_the_iphone_was_in_front() {
    let records = [
        found("here-a", vec![(SEEN_FIELD.to_owned(), Value::Number(5.0))]),
        found("here-b", vec![(SEEN_FIELD.to_owned(), Value::Number(9.0))]),
        found("cmd-1", vec![(SEEN_FIELD.to_owned(), Value::Number(99.0))]),
    ];
    assert_eq!(presence(&records), Some(9.0));
    assert_eq!(presence(&records[2..]), None);
}

#[test]
fn times_become_whole_milliseconds() {
    assert_eq!(millis(1_234.9), 1_234);
    assert_eq!(millis(-1.0), 0);
    assert_eq!(millis(f64::NAN), 0);
}

use std::sync::Mutex;
use std::sync::mpsc;

use ide_companion::{Backing, COMMAND_LIFETIME_MS, Device, Image, Kind, Want};
use ide_core::LockIgnoringPoison;

use crate::testing::{agent, identity, report, tab};
use ide_server_terminals::testing::open_terminal;

/// What the fake store answers and what it was asked.
#[derive(Default)]
struct Script {
    ready: bool,
    assets: bool,
    failure: Option<Error>,
    /// Saves fail while set.
    unsaved: bool,
    keeps_all: bool,
    found: Vec<Found>,
    looked_up: Vec<Found>,
    lookups: Vec<Vec<String>>,
    saves: Vec<(Priority, Save)>,
    deletes: Vec<(Priority, Vec<String>)>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Script>>);

impl Fake {
    fn ready() -> Fake {
        let fake = Fake::default();
        fake.0.lock_ignoring_poison().ready = true;
        fake
    }

    fn script(&self) -> std::sync::MutexGuard<'_, Script> {
        self.0.lock_ignoring_poison()
    }

    fn saved(&self, kind: &str) -> Vec<(Priority, Save)> {
        let saves = self.script().saves.clone();
        saves.into_iter().filter(|(_, (k, _, _))| k == kind).collect()
    }

    fn deleted(&self) -> Vec<(Priority, Vec<String>)> {
        let deletes = self.script().deletes.clone();
        deletes.into_iter().filter(|(_, names)| !names.is_empty()).collect()
    }
}

impl Store for Fake {
    fn ready(&self) -> bool {
        self.script().ready
    }

    fn query(&self, _: Priority, _: &str, _: &[&str]) -> Result<Vec<Found>, Error> {
        let script = self.script();
        match &script.failure {
            Some(failure) => Err(failure.clone()),
            None => Ok(script.found.clone()),
        }
    }

    fn lookup(&self, _: Priority, names: &[String], _: &[&str]) -> Result<Vec<Found>, Error> {
        let mut script = self.script();
        script.lookups.push(names.to_vec());
        Ok(script.looked_up.clone())
    }

    fn save_all(&self, priority: Priority, records: &[Save]) -> Result<(), Error> {
        let mut script = self.script();
        if script.unsaved {
            return Err(Error::Failed("offline".into()));
        }
        script
            .saves
            .extend(records.iter().map(|record| (priority, record.clone())));
        Ok(())
    }

    fn delete_all(&self, priority: Priority, names: &[String]) -> Result<(), Error> {
        if self.script().keeps_all {
            return Err(Error::Failed("offline".into()));
        }
        self.script().deletes.push((priority, names.to_vec()));
        Ok(())
    }

    fn takes_assets(&self) -> bool {
        self.script().assets
    }
}

fn bridge(store: &Fake, device: Device) -> (Bridge<Fake>, mpsc::Receiver<Wake>) {
    let (answers, wakes) = mpsc::channel();
    (Bridge::new(store.clone(), identity(device), answers), wakes)
}

fn command(id: &str, sent: f64, action: Action) -> Command {
    Command {
        id: id.into(),
        sent,
        action,
        spoken: false,
    }
}

fn command_found(command: &Command) -> Found {
    found(
        &command.record(),
        vec![(COMMAND_FIELD.to_owned(), Value::Text(to_json(command)))],
    )
}

fn ids() -> crate::ids::Ids {
    identity(Device::Mac).ids()
}

fn close(session: String) -> Action {
    Action::Close { session }
}

/// The receipts written, by command, with how each ended.
fn receipts(store: &Fake) -> Vec<(String, Outcome)> {
    (store.saved(RECEIPT_TYPE).into_iter())
        .map(|(_, (_, _, fields))| {
            let json = fields
                .iter()
                .find(|(key, _)| key == RECEIPT_FIELD)
                .and_then(|(_, value)| value.text().map(str::to_owned))
                .expect("a receipt field");
            let receipt: Receipt = ide_companion::from_json(&json).expect("a receipt");
            (receipt.command, receipt.outcome)
        })
        .collect()
}

#[test]
fn a_round_publishes_the_state_once_and_then_only_as_a_heartbeat() {
    let hub = Server::new();
    hub.tabs()
        .report(1, report(vec![tab("t-1", Kind::Terminal, Backing::Client)]));
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    assert_eq!(bridge.round(&hub), Duration::from_secs(60), "no iPhone in front");
    let states = store.saved(RECORD_TYPE);
    assert_eq!(states.len(), 1);
    let (priority, (_, name, fields)) = &states[0];
    assert_eq!((*priority, name.as_str()), (Priority::State, "mac-abc.def.0"));
    assert!(matches!(&fields[0], (key, Value::Text(_)) if key == FIELD));
    bridge.round(&hub);
    assert_eq!(
        store.saved(RECORD_TYPE).len(),
        1,
        "nothing changed, the heartbeat is not due"
    );
    bridge.published -= HEARTBEAT_MS;
    bridge.round(&hub);
    assert_eq!(store.saved(RECORD_TYPE).len(), 2, "the heartbeat");
}

#[test]
fn a_failed_round_waits_before_the_next() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    store.script().failure = Some(Error::Failed("offline".into()));
    assert_eq!(bridge.round(&hub), FAILED_WAIT);
    assert!(store.script().saves.is_empty());
}

#[test]
fn a_command_for_this_server_is_carried_out_answered_and_deleted_once() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let now = now_ms();
    let ours = command("c1", now, close(ids().terminal(4)));
    let other = command("c2", now, close("other.0-t4".into()));
    let watch = command(
        "c3",
        now,
        Action::Watch {
            sessions: vec![ids().terminal(4)],
        },
    );
    store.script().found = vec![command_found(&ours), command_found(&other), command_found(&watch)];
    bridge.round(&hub);
    assert_eq!(receipts(&store), [("c1".to_owned(), Outcome::Done)]);
    assert_eq!(
        store.script().lookups,
        [vec![receipt_record("c1")]],
        "an earlier run may have answered it"
    );
    assert_eq!(store.deleted(), [(Priority::Control, vec![ours.record()])]);
    let swept: Vec<&str> = bridge.written.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(swept, [receipt_record("c1").as_str()]);
    bridge.round(&hub);
    assert_eq!(receipts(&store).len(), 1, "a command is carried out once");
}

#[test]
fn without_an_answer_from_the_agents_thread_a_round_keeps_the_commands_and_the_published_state() {
    let hub = Server::new();
    hub.tabs()
        .report(1, report(vec![tab("t-1", Kind::Terminal, Backing::Client)]));
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    bridge.round(&hub);
    assert_eq!(store.saved(RECORD_TYPE).len(), 1);

    let release = hub.agents().hold();
    hub.agents().set_patience(Duration::from_millis(10));
    let ours = command("c1", now_ms(), close(ids().terminal(4)));
    store.script().found = vec![command_found(&ours)];
    bridge.published -= HEARTBEAT_MS;
    bridge.round(&hub);
    assert!(receipts(&store).is_empty(), "the command waits for the next round");
    assert!(store.deleted().is_empty());
    assert_eq!(store.saved(RECORD_TYPE).len(), 1, "no answer is no list of sessions");

    drop(release);
    hub.agents().set_patience(Duration::from_secs(10));
    bridge.round(&hub);
    assert_eq!(receipts(&store), [("c1".to_owned(), Outcome::Done)]);
    assert_eq!(store.saved(RECORD_TYPE).len(), 2, "the heartbeat follows");
}

#[test]
fn a_command_an_earlier_run_answered_is_only_deleted() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let old = command("c1", now_ms(), close(ids().terminal(4)));
    store.script().found = vec![command_found(&old)];
    store.script().looked_up = vec![found(&receipt_record("c1"), Vec::new())];
    bridge.round(&hub);
    assert!(receipts(&store).is_empty());
    assert_eq!(store.deleted(), [(Priority::Control, vec![old.record()])]);
}

#[test]
fn a_command_of_a_newer_iphone_is_refused_once_by_the_server_it_names() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let unknown = |id: &str, session: String| {
        let json = serde_json::json!({"id": id, "sent": now_ms(), "action": {"teleport": {"session": session}}});
        found(
            &format!("cmd-{id}"),
            vec![(COMMAND_FIELD.to_owned(), Value::Text(json.to_string()))],
        )
    };
    store.script().found = vec![unknown("c1", ids().terminal(4)), unknown("c2", "other-t4".into())];
    bridge.round(&hub);
    bridge.round(&hub);
    let too_old = Outcome::Refused(splat_i18n::t("Der Server ist zu alt dafür.").to_owned());
    assert_eq!(receipts(&store), [("c1".to_owned(), too_old)]);
    assert!(
        (store.deleted().iter()).all(|(_, names)| names == &["cmd-c1".to_owned()]),
        "the other server's command stays for it"
    );
}

#[test]
fn a_command_that_came_too_late_is_refused() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let late = command("c1", now_ms() - COMMAND_LIFETIME_MS + 1_000.0, close(ids().terminal(4)));
    bridge.launched = 0.0;
    store.script().found = vec![command_found(&late)];
    let found = store.script().found.clone();
    let commands = bridge.commands(&hub, found).expect("read");
    assert_eq!(commands.len(), 1);
    assert!(store.script().lookups.is_empty(), "sent after this run started");
    let agents = Vec::new();
    let mut late = late;
    late.sent = 1.0;
    bridge
        .carry_out(&hub, &agents, &late.record(), &late)
        .expect("carried out");
    assert_eq!(
        receipts(&store),
        [(
            "c1".to_owned(),
            Outcome::Refused(splat_i18n::t("Der Befehl kam zu spät auf dem Server an.").to_owned())
        )]
    );
}

#[test]
fn the_iphones_presence_carries_its_commands_and_keeps_the_server_alive() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let now = now_ms();
    let hinted = vec![
        command("c1", now, close(ids().terminal(4))),
        command("c1", now, close(ids().terminal(4))),
    ];
    store.script().found = vec![found(
        &format!("{HERE_PREFIX}phone"),
        vec![
            (COMMAND_FIELD.to_owned(), Value::Text(to_json(&hinted))),
            (SEEN_FIELD.to_owned(), Value::Number(now)),
        ],
    )];
    assert_eq!(bridge.round(&hub), Duration::from_secs(2), "the iPhone is in front");
    assert_eq!(receipts(&store).len(), 1, "the same command twice goes once");
    let alive = store.saved(COMMAND_TYPE);
    assert_eq!(alive.len(), 1);
    assert_eq!(alive[0].1.1, format!("{ALIVE_PREFIX}abc.def.0"));
    bridge.round(&hub);
    assert_eq!(store.saved(COMMAND_TYPE).len(), 1, "a sign of life every ten seconds");
}

#[test]
fn what_only_the_mac_can_do_is_handed_on_and_answered_through_the_wakes() {
    let hub = Server::new();
    hub.tabs().report(1, report(Vec::new()));
    let store = Fake::ready();
    let (mut bridge, wakes) = bridge(&store, Device::Mac);
    let push = command(
        "c1",
        now_ms(),
        Action::Push {
            workspace: ids().workspace(std::path::Path::new("/w/app")),
            head: "h".into(),
        },
    );
    bridge.carry_out(&hub, &[], &push.record(), &push).expect("handed on");
    assert!(store.deleted().is_empty(), "the command stays until the Mac answered");
    let Ok(Wake::Answered { command, handled }) = wakes.recv_timeout(Duration::from_secs(10)) else {
        panic!("no answer came back");
    };
    assert_eq!(command, "c1");
    assert!(matches!(*handled, Handled::Refused(_)), "the client is gone");
    bridge.answered(&hub, &command, *handled).expect("written");
    assert!(matches!(&receipts(&store)[..], [(id, Outcome::Refused(_))] if id == "c1"));
    assert_eq!(store.deleted(), [(Priority::Control, vec![push.record()])]);
    bridge.carry_out(&hub, &[], &push.record(), &push).expect("found again");
    assert_eq!(receipts(&store).len(), 1, "answered once, not handed on again");
}

#[test]
fn a_command_no_thread_hands_on_waits_for_the_next_round_instead_of_running_forever() {
    let hub = Server::new();
    hub.tabs().report(1, report(Vec::new()));
    let store = Fake::ready();
    let (mut bridge, wakes) = bridge(&store, Device::Mac);
    let push = command(
        "c1",
        now_ms(),
        Action::Push {
            workspace: ids().workspace(std::path::Path::new("/w/app")),
            head: "h".into(),
        },
    );
    bridge.spawner = |_| Err(std::io::Error::other("no threads"));
    bridge.carry_out(&hub, &[], &push.record(), &push).expect("not run");
    assert!(!hub.companion().once().taken("c1"), "it does not count as running");
    assert!(store.deleted().is_empty(), "its record stays");
    assert!(receipts(&store).is_empty());

    bridge.spawner = spawn;
    bridge.carry_out(&hub, &[], &push.record(), &push).expect("handed on");
    let answered = wakes.recv_timeout(Duration::from_secs(10));
    assert!(matches!(answered, Ok(Wake::Answered { command, .. }) if command == "c1"));
}

#[test]
fn a_prompt_runs_only_with_all_its_images_and_waits_while_its_record_is_not_read() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let prompt = command(
        "c1",
        now_ms(),
        Action::Prompt {
            session: ids().agent(4),
            text: "look".into(),
            images: vec![Image {
                name: None,
                media_type: "image/png".into(),
                field: ide_companion::image_field(0),
                data: None,
            }],
        },
    );
    bridge
        .carry_out(&hub, &[], &prompt.record(), &prompt)
        .expect("carried out");
    assert_eq!(store.script().lookups, [vec![prompt.record()]]);
    assert!(
        receipts(&store).is_empty(),
        "a record not read now is read again next round"
    );
    assert!(!hub.companion().once().taken("c1"));

    store.script().looked_up = vec![found(&prompt.record(), Vec::new())];
    bridge
        .carry_out(&hub, &[], &prompt.record(), &prompt)
        .expect("carried out");
    let lost = match images::lost() {
        Handled::Refused(why) => Outcome::Refused(why),
        other => panic!("a refusal, not {other:?}"),
    };
    assert_eq!(
        receipts(&store),
        [("c1".to_owned(), lost)],
        "a missing image refuses the prompt"
    );

    let scratch = ide_core::testing::Scratch::new("server-bridge-prompt-image");
    let asset = scratch.path().join("asset");
    std::fs::write(&asset, b"png").unwrap();
    let again = command("c2", now_ms(), prompt.action.clone());
    store.script().looked_up = vec![found(
        &again.record(),
        vec![(ide_companion::image_field(0), Value::Asset(asset.clone()))],
    )];
    bridge
        .carry_out(&hub, &[], &again.record(), &again)
        .expect("carried out");
    assert!(!asset.exists(), "the image was taken");
    let (id, outcome) = receipts(&store).pop().expect("a receipt");
    assert_eq!(id, "c2");
    assert!(
        matches!(outcome, Outcome::Refused(why) if !why.contains("Bild")),
        "with its image it goes to the session, which is gone"
    );
}

#[test]
fn an_unclear_end_is_a_refusal_marked_unclear() {
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    bridge.answer("u", commands::unknown()).expect("written");
    bridge.answer("r", Handled::Refused("no".into())).expect("written");
    let unclear: Vec<(String, bool)> = (store.saved(RECEIPT_TYPE).into_iter())
        .filter_map(|(_, (_, _, fields))| {
            let json = fields
                .iter()
                .find(|(key, _)| key == RECEIPT_FIELD)?
                .1
                .text()?
                .to_owned();
            let receipt: Receipt = ide_companion::from_json(&json)?;
            assert!(
                matches!(receipt.outcome, Outcome::Refused(_)),
                "an older iPhone reads a refusal"
            );
            Some((receipt.command, receipt.unclear))
        })
        .collect();
    assert_eq!(unclear, [("u".to_owned(), true), ("r".to_owned(), false)]);
}

#[test]
fn every_way_a_command_ends_is_answered_as_its_receipt_says() {
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    bridge.answer("silent", Handled::Silent).expect("nothing to write");
    assert!(store.script().saves.is_empty());
    let detail = Detail::Text(ide_companion::TextTail::of("t", vec!["a".into()], 10));
    bridge.answer("d", Handled::Detail(detail.clone())).expect("written");
    let file = std::env::temp_dir().join(format!("bridge-asset-{}", std::process::id()));
    bridge
        .answer("a", Handled::DetailAsset(detail, file.clone()))
        .expect("written");
    bridge
        .answer(
            "f",
            Handled::Forward {
                connection: 1,
                action: close(ids().terminal(1)),
            },
        )
        .expect("written");
    let outcomes: Vec<(String, bool)> = (receipts(&store).into_iter())
        .map(|(id, outcome)| (id, outcome == Outcome::Done))
        .collect();
    assert_eq!(outcomes, [("d".into(), true), ("a".into(), true), ("f".into(), false)]);
    let details: Vec<String> = (store.saved(DETAIL_TYPE).into_iter())
        .map(|(_, (_, name, fields))| {
            assert!(
                !fields.iter().any(|(key, _)| key == ide_companion::DETAIL_ASSET),
                "no files here"
            );
            name
        })
        .collect();
    assert_eq!(details, [detail_record("d"), detail_record("a")]);
}

#[test]
fn the_file_a_large_detail_goes_in_is_removed_once_saved() {
    let store = Fake::ready();
    store.script().assets = true;
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let picture = Detail::Picture(ide_companion::Picture {
        media_type: "image/png".into(),
        data: "x".repeat(ide_companion::DETAIL_INLINE_BYTES),
    });
    bridge.answer("scratch", Handled::Detail(picture)).expect("written");
    let saved = store.saved(DETAIL_TYPE);
    let (_, (_, _, fields)) = saved.first().expect("the detail");
    let Some((_, Value::Asset(file))) = fields.first() else {
        panic!("no asset: {fields:?}");
    };
    assert!(!file.exists());
}

#[test]
fn a_large_detail_or_its_file_goes_as_an_asset_where_the_store_takes_files() {
    let store = Fake::ready();
    store.script().assets = true;
    let (bridge, _wakes) = bridge(&store, Device::Mac);
    let keys = |save: &Save| save.2.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
    let big = Detail::Text(ide_companion::TextTail::of(
        "t",
        vec!["x".repeat(ide_companion::DETAIL_INLINE_BYTES)],
        10,
    ));
    let save = bridge.detail_save("detail-big", &big, None, 5.0);
    assert_eq!(keys(&save), [ide_companion::DETAIL_ASSET, DETAIL_AT]);
    if let Some((_, Value::Asset(file))) = save.2.first() {
        assert!(std::fs::metadata(file).expect("written").len() > 0);
        std::fs::remove_file(file).expect("removes");
    }
    let small = Detail::Text(ide_companion::TextTail::of("t", Vec::new(), 10));
    let file = std::path::PathBuf::from("/tmp/shot.png");
    let save = bridge.detail_save("detail-small", &small, Some(file), 5.0);
    assert_eq!(keys(&save), [DETAIL_FIELD, ide_companion::DETAIL_ASSET, DETAIL_AT]);
    let save = bridge.detail_save("detail-small", &small, None, 5.0);
    assert_eq!(keys(&save), [DETAIL_FIELD, DETAIL_AT]);
    assert_eq!(save.2[1].1, Value::Number(5.0));
}

#[test]
fn threads_and_waiting_requests_are_written_when_they_change_and_deleted_when_they_end() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let mut working = agent(5, "claude", "/w/app", None, "Fix");
    working.thread.apply(ide_thread::Update::Put {
        lane: ide_thread::Lane::Main,
        key: None,
        at: std::time::SystemTime::now(),
        entry: ide_thread::EntryKind::PermissionRequest(ide_thread::PermissionRequest {
            request_id: "req-1".into(),
            tool_call: None,
            tool_name: "Bash".into(),
            title: Some("Run ls".into()),
            description: None,
            reason: None,
            blocked_path: None,
            input: serde_json::json!({ "command": "ls" }),
            options: vec![ide_thread::PermissionOption::AllowOnce],
            default_to_no: false,
            state: ide_thread::RequestState::Pending,
            answered_by: None,
        }),
    });
    let agents = vec![working];
    store.script().unsaved = true;
    assert!(bridge.write_threads(&hub, &agents, &viewers::Want::All).is_err());
    assert!(
        bridge.threads.is_empty() && bridge.waits.is_empty() && bridge.written.is_empty(),
        "nothing counts as written before the save succeeded"
    );
    store.script().unsaved = false;
    bridge
        .write_threads(&hub, &agents, &viewers::Want::All)
        .expect("written");
    let session = ids().agent(5);
    let threads = store.saved(THREAD_TYPE);
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].1.1, thread_record(&session));
    let json = threads[0].1.2[0].1.text().expect("the thread's JSON").to_owned();
    assert!(
        json.starts_with("{\"revision\":"),
        "the record carries its revision (E419)"
    );
    let waits = store.saved(WAIT_TYPE);
    assert_eq!(waits.len(), 1);
    let fields = &waits[0].1.2;
    assert_eq!(fields[0].1, Value::Text("Studio · Fix".into()));
    assert_eq!(fields[1].1, Value::Text("Run ls".into()));
    assert_eq!(fields[2].1, Value::Text(session.clone()));
    bridge
        .write_threads(&hub, &agents, &viewers::Want::All)
        .expect("unchanged");
    assert_eq!(store.script().saves.len(), 2, "nothing new to write");
    bridge.write_threads(&hub, &[], &viewers::Want::All).expect("ended");
    assert_eq!(store.deleted(), [(Priority::Bulk, vec![thread_record(&session)])]);
    assert!(bridge.threads.is_empty());
}

#[test]
fn only_a_watched_thread_is_written_and_once_anew_when_the_watch_begins() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let agents = vec![
        agent(5, "claude", "/w/app", None, "Fix"),
        agent(6, "claude", "/w/app", None, "Other"),
    ];
    let watched = viewers::Want::Only([ids().agent(5)].into());
    let texts = |store: &Fake| -> Vec<(String, String)> {
        (store.saved(THREAD_TYPE).into_iter())
            .map(|(_, (_, name, fields))| (name, fields[0].1.text().expect("the thread's JSON").to_owned()))
            .collect()
    };
    let mut write = |want: &viewers::Want| bridge.write_threads(&hub, &agents, want).expect("written");
    write(&viewers::Want::Nothing);
    assert_eq!(texts(&store), [], "no iPhone looks");
    write(&watched);
    write(&watched);
    let first = texts(&store);
    assert_eq!(first.len(), 1, "unchanged, it is written once: {first:?}");
    assert_eq!(first[0].0, thread_record(&ids().agent(5)));
    write(&viewers::Want::Nothing);
    assert_eq!(store.deleted(), [], "a thread nobody watches keeps its record");
    write(&watched);
    let again = texts(&store);
    assert_eq!(again.len(), 2, "a new watch has it written anew");
    assert_ne!(
        again[0].1, again[1].1,
        "with a new revision, which the iPhone waits for"
    );
}

#[test]
fn a_round_writes_the_thread_the_iphones_presence_names() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let now = now_ms();
    let session = ids().agent(5);
    let watch = Action::Watch {
        sessions: vec![session.clone(), "other-1.2-3".into()],
    };
    let here = found(
        &format!("{HERE_PREFIX}phone"),
        vec![
            (
                COMMAND_FIELD.to_owned(),
                Value::Text(to_json(&vec![command("w1", now, watch)])),
            ),
            (SEEN_FIELD.to_owned(), Value::Number(now)),
        ],
    );
    bridge.look_who_watches(std::slice::from_ref(&here), now);
    assert_eq!(bridge.viewers.want(now), viewers::Want::Only([session].into()));
    assert!(
        bridge.commands(&hub, vec![here]).expect("read").is_empty(),
        "a watch is no command"
    );
    bridge.look_who_watches(&[], now);
    assert_eq!(
        bridge.viewers.want(now),
        viewers::Want::Nothing,
        "its presence record is gone"
    );
}

#[test]
fn what_outlived_its_lifetime_is_swept() {
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let now = now_ms();
    bridge.written = vec![("old".into(), now - DETAIL_LIFETIME_MS - 1.0), ("new".into(), now)];
    store.script().keeps_all = true;
    assert!(bridge.sweep(now).is_err());
    assert_eq!(bridge.written.len(), 2, "tried again with the next round");
    store.script().keeps_all = false;
    bridge.sweep(now).expect("swept");
    assert_eq!(store.deleted(), [(Priority::Bulk, vec!["old".to_owned()])]);
    assert_eq!(bridge.written.len(), 1);
    bridge.sweep(now).expect("nothing to sweep");
    assert_eq!(store.deleted().len(), 1);
}

#[test]
fn turned_off_the_server_leaves_the_iphone_at_once() {
    let hub = Server::new();
    let store = Fake::ready();
    let (mut mac, _wakes) = bridge(&store, Device::Mac);
    assert!(!mac.allowed(&hub), "only after its app said so");
    let mut off = report(Vec::new());
    off.companion = false;
    hub.tabs().report(1, off);
    mac.last_snapshot = "{}".into();
    assert!(!mac.allowed(&hub));
    assert_eq!(store.deleted(), [(Priority::State, vec!["mac-abc.def.0".to_owned()])]);
    assert!(mac.last_snapshot.is_empty());
}

#[test]
fn a_fetched_terminal_is_watched_live() {
    let dir = ide_core::testing::Scratch::new("bridge-live");
    let hub = Server::new();
    let id = open_terminal(hub.terminals(), dir.path(), "echo ready; exec cat");
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let session = ids().terminal(id);
    ide_core::testing::eventually(Duration::from_secs(10), "the terminal said ready and runs cat", || {
        crate::terminal_tail::tail(&hub, &ids(), &session).is_some_and(|tail| {
            tail.lines.iter().any(|line| line.contains("ready"))
                && tail.running.as_ref().is_some_and(|running| running.contains("cat"))
        })
    });
    let fetch = command(
        "c1",
        now_ms(),
        Action::Fetch(Want::Terminal {
            session: session.clone(),
        }),
    );
    bridge.carry_out(&hub, &[], &fetch.record(), &fetch).expect("fetched");
    assert_eq!(store.saved(DETAIL_TYPE).len(), 1, "the lines as the receipt's detail");
    assert!(bridge.live.contains_key(&session));
    bridge.write_live(&hub, now_ms()).expect("written");
    let live = store.saved(DETAIL_TYPE);
    assert_eq!(live.len(), 2);
    assert_eq!(
        (live[1].0, live[1].1.1.as_str()),
        (Priority::Watched, live_record(&session).as_str())
    );
    bridge.write_live(&hub, now_ms()).expect("unchanged");
    assert_eq!(store.saved(DETAIL_TYPE).len(), 2, "the same lines go once");
    bridge
        .write_live(&hub, now_ms() + LIVE_WATCH_MS + 1.0)
        .expect("expired");
    assert!(bridge.live.is_empty());
    hub.terminals().close(id);
}

#[test]
fn lines_of_a_watched_terminal_whose_save_failed_are_written_with_the_next_round() {
    let dir = ide_core::testing::Scratch::new("bridge-live-unsaved");
    let hub = Server::new();
    let id = open_terminal(hub.terminals(), dir.path(), "echo ready; exec cat");
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let session = ids().terminal(id);
    bridge
        .live
        .insert(session.clone(), (now_ms() + LIVE_WATCH_MS, String::new()));
    store.script().unsaved = true;
    assert!(bridge.write_live(&hub, now_ms()).is_err());
    assert_eq!(bridge.live[&session].1, "", "nothing counts as written");
    store.script().unsaved = false;
    bridge.write_live(&hub, now_ms()).expect("written");
    let live = store.saved(DETAIL_TYPE);
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].1.1, live_record(&session));
    hub.terminals().close(id);
}

#[test]
fn the_bridge_writes_answers_while_icloud_is_not_ready_and_ends_with_the_hub() {
    let hub = Server::new();
    let store = Fake::default();
    let (answers, wakes) = mpsc::channel();
    let tell = answers.clone();
    let (weak, kept) = (Arc::downgrade(&hub), store.clone());
    let running = std::thread::spawn(move || run(kept, &weak, identity(Device::Mac), (answers, wakes)));
    tell.send(Wake::Answered {
        command: "c1".into(),
        handled: Box::new(Handled::Done),
    })
    .expect("the bridge listens");
    ide_core::testing::eventually(Duration::from_secs(10), "a receipt", || !receipts(&store).is_empty());
    assert_eq!(receipts(&store), [("c1".to_owned(), Outcome::Done)]);
    assert!(!hub.companion().bridging(), "before iCloud is ready nothing is bridged");
    assert!(store.saved(RECORD_TYPE).is_empty());
    drop(hub);
    tell.send(Wake::Changed).expect("the bridge listens");
    running.join().expect("the bridge ends with the hub");
}

#[test]
fn a_server_without_its_app_tells_the_iphone_that_a_pipeline_failed_once() {
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let hub = Server::new();
    let shown = |status| ide_companion::Snapshot {
        workspaces: vec![ide_companion::Workspace {
            served: None,
            id: "l-1".into(),
            name: "api".into(),
            path: "~/api".into(),
            mac: "box".into(),
            remote: None,
            agents: Vec::new(),
            trusted: true,
            runs_untrusted: true,
            orders: false,
            git: None,
            ci: Some(ide_companion::CiSummary {
                status,
                end: ide_companion::CiEnd::Success,
                text: String::new(),
            }),
        }],
        ..ide_companion::Snapshot::default()
    };
    bridge
        .tell(&hub, &shown(ide_companion::Status::Running), 1_000.0)
        .unwrap();
    assert!(
        store.saved(WAIT_TYPE).is_empty(),
        "the first snapshot only sets what was"
    );
    bridge
        .tell(&hub, &shown(ide_companion::Status::Failed), 2_000.0)
        .unwrap();
    bridge
        .tell(&hub, &shown(ide_companion::Status::Failed), 3_000.0)
        .unwrap();
    let saved = store.saved(WAIT_TYPE);
    assert_eq!(saved.len(), 1);
    assert!(saved[0].1.1.starts_with("ci-l-1-"), "{}", saved[0].1.1);
}

#[test]
fn the_records_an_earlier_run_left_are_taken_over_and_deleted_in_time() {
    let store = Fake::ready();
    let record = |name: &str, kind: &str, at: f64| Found {
        name: name.into(),
        kind: kind.into(),
        modified: None,
        fields: vec![(DETAIL_AT.to_owned(), Value::Number(at))],
    };
    let long_ago = now_ms() - DETAIL_LIFETIME_MS - 1_000.0;
    store.script().found = vec![
        record("thread-abc.def.0-a3", THREAD_TYPE, 0.0),
        record("thread-other.0-a3", THREAD_TYPE, 0.0),
        record("receipt-c-1", RECEIPT_TYPE, long_ago),
        record("wait-abc.def.0-a3-t1", WAIT_TYPE, long_ago),
        record("detail-c-2", DETAIL_TYPE, now_ms()),
    ];
    let hub = Server::new();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    bridge.take_over().expect("taken over");
    bridge.write_threads(&hub, &[], &viewers::Want::All).expect("written");
    bridge.sweep(now_ms()).expect("swept");
    let deleted: Vec<String> = store.deleted().into_iter().flat_map(|(_, names)| names).collect();
    for gone in ["thread-abc.def.0-a3", "receipt-c-1", "wait-abc.def.0-a3-t1"] {
        assert!(
            deleted.iter().any(|name| name == gone),
            "{gone} goes (F14): {deleted:?}"
        );
    }
    for kept in ["thread-other.0-a3", "detail-c-2"] {
        assert!(!deleted.iter().any(|name| name == kept), "{kept} stays: {deleted:?}");
    }
}

#[test]
fn a_notice_that_could_not_be_saved_goes_out_with_the_next_round() {
    let store = Fake::ready();
    let (mut bridge, _wakes) = bridge(&store, Device::Mac);
    let hub = Server::new();
    let shown = |status| ide_companion::Snapshot {
        workspaces: vec![ide_companion::Workspace {
            served: None,
            id: "l-1".into(),
            name: "api".into(),
            path: "~/api".into(),
            mac: "box".into(),
            remote: None,
            agents: Vec::new(),
            trusted: true,
            runs_untrusted: true,
            orders: false,
            git: None,
            ci: Some(ide_companion::CiSummary {
                status,
                end: ide_companion::CiEnd::Success,
                text: String::new(),
            }),
        }],
        ..ide_companion::Snapshot::default()
    };
    let failed = shown(ide_companion::Status::Failed);
    (bridge.tell(&hub, &shown(ide_companion::Status::Running), 1_000.0)).expect("nothing to tell");
    store.script().unsaved = true;
    assert!(bridge.tell(&hub, &failed, 2_000.0).is_err(), "iCloud took nothing");
    store.script().unsaved = false;
    bridge.tell(&hub, &failed, 3_000.0).expect("told now");
    bridge.tell(&hub, &failed, 4_000.0).expect("nothing left to tell");
    assert_eq!(store.saved(WAIT_TYPE).len(), 1, "told once");
}

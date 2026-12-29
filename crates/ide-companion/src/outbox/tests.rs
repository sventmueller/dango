use super::*;
use crate::COMMAND_LIFETIME_MS;

fn prompt(id: &str, session: &str, sent: f64, images: Vec<PathBuf>) -> Entry {
    let command = Command {
        id: id.into(),
        sent,
        action: Action::Prompt {
            session: session.into(),
            text: format!("text of {id}"),
            images: Vec::new(),
        },
        spoken: false,
    };
    Entry::new(command, images)
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("outbox-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn ids(queue: &[Entry]) -> Vec<String> {
    queue.iter().map(|entry| entry.command.id.clone()).collect()
}

#[test]
fn a_prompt_waits_in_the_file_until_its_receipt_and_shows_once_it_can_no_longer_go() {
    let folder = folder("wait");
    let path = folder.join("outbox.json");
    let image = folder.join("prompt-1.jpg");
    std::fs::write(&image, b"jpeg").unwrap();
    let mut outbox = Outbox::default();
    outbox.add(prompt("a", "s", 1_000.0, Vec::new()), 0.0).unwrap();
    outbox.add(prompt("b", "s", 2_000.0, vec![image.clone()]), 0.0).unwrap();
    outbox
        .add(prompt("c", "t", 3_000.0, vec![folder.join("gone.jpg")]), 0.0)
        .unwrap();
    outbox.add(prompt("a", "s", 1_000.0, Vec::new()), 0.0).unwrap();
    write_atomic(&path, &outbox.encode()).unwrap();
    let mut read = Outbox::load(&path, 4_000.0).unwrap();
    assert_eq!(ids(&read.of_session("s")), ["b", "a"]);
    assert_eq!(read.get("b").map(Entry::text), Some("text of b"));
    assert_eq!(
        read.get("b").map(Entry::assets),
        Some(vec![(image_field(0), image.clone())])
    );
    let queues: Vec<Vec<String>> = read.queues(4_000.0).iter().map(|queue| ids(queue)).collect();
    assert_eq!(
        queues,
        [vec!["a", "b"]],
        "in the order sent, without the one whose image is gone"
    );
    assert_eq!(
        read.get("c").and_then(|entry| entry.hold(4_000.0)),
        Some(Hold::ImageGone)
    );
    assert_eq!(ids(&read.of_session("t")), ["c"], "its row still shows");
    let late = 2_000.0 + COMMAND_LIFETIME_MS + 1.0;
    assert!(read.queues(late).is_empty());
    assert_eq!(read.get("b").and_then(|entry| entry.hold(late)), Some(Hold::Expired));
    assert_eq!(read.images(), HashSet::from([image, folder.join("gone.jpg")]));
    assert!(read.remove(&["a".into(), "b".into(), "c".into()]));
    assert!(!read.remove(&["a".into()]));
    write_atomic(&path, &read.encode()).unwrap();
    assert!(!path.exists(), "an empty outbox leaves no file");
    assert!(Outbox::load(&path, 0.0).unwrap().is_empty());
    assert!(Outbox::load(&path, 0.0).unwrap().queues(0.0).is_empty());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_file_that_does_not_parse_is_moved_aside_rather_than_overwritten() {
    let folder = folder("aside");
    let path = folder.join("outbox.json");
    std::fs::write(&path, b"{\"entries\": [tru").unwrap();
    let read = Outbox::load(&path, 5_000.0).unwrap();
    assert!(read.queues(5_000.0).is_empty());
    assert!(!path.exists());
    let aside = folder.join("outbox.json.unreadable-5000");
    assert_eq!(std::fs::read(&aside).unwrap(), b"{\"entries\": [tru");
    std::fs::write(folder.join("outbox.json.unreadable-4000.told"), b"{").unwrap();
    assert_eq!(asides(&path).unwrap(), [aside]);
    assert!(asides(&folder.join("gone/outbox.json")).unwrap().is_empty());
    assert!(!folder.join("outbox.json.new").exists());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn an_unclear_prompt_goes_again_under_its_id_and_a_refused_one_does_not() {
    let mut outbox = Outbox::default();
    for (id, sent) in [("a", 1.0), ("b", 2.0), ("c", 3.0)] {
        outbox.add(prompt(id, "s", sent, Vec::new()), 0.0).unwrap();
    }
    outbox.add(prompt("x", "t", 1.5, Vec::new()), 0.0).unwrap();
    assert!(outbox.note("a", Note::Unclear));
    assert!(outbox.note("b", Note::Refused("gone".into())));
    assert!(!outbox.note("z", Note::Unclear));
    let queues: Vec<Vec<String>> = outbox.queues(10.0).iter().map(|queue| ids(queue)).collect();
    assert_eq!(queues, [vec!["a", "c"], vec!["x"]]);
    let json = String::from_utf8(outbox.encode()).unwrap();
    let read: Outbox = serde_json::from_str(&json).unwrap();
    assert_eq!(
        read.get("b").and_then(|entry| entry.note.clone()),
        Some(Note::Refused("gone".into()))
    );
}

#[test]
fn the_known_lines_survive_the_file_and_an_older_file_reads_without_them() {
    let mut entry = prompt("a", "s", 1.0, Vec::new());
    entry.known = Some(vec![3, 7]);
    let json = serde_json::to_string(&entry).unwrap();
    assert_eq!(serde_json::from_str::<Entry>(&json).unwrap().known, Some(vec![3, 7]));
    let older = serde_json::to_string(&prompt("a", "s", 1.0, Vec::new())).unwrap();
    assert!(!older.contains("known") && !older.contains("note"));
    assert_eq!(serde_json::from_str::<Entry>(&older).unwrap().known, None);
}

#[test]
fn a_full_outbox_refuses_a_prompt_without_dropping_one_that_can_no_longer_go() {
    let mut outbox = Outbox::default();
    let late = COMMAND_LIFETIME_MS + 100.0;
    outbox.add(prompt("old", "s", 1.0, Vec::new()), 0.0).unwrap();
    for n in 1..MOST_ENTRIES {
        outbox
            .add(prompt(&format!("p{n}"), "s", late, Vec::new()), late)
            .unwrap();
    }
    assert_eq!(outbox.add(prompt("new", "s", late, Vec::new()), late), Err(Full));
    assert!(outbox.get("old").is_some(), "the expired one stays as a draft");
    assert!(outbox.get("new").is_none());
    assert_eq!(outbox.entries().len(), MOST_ENTRIES, "nothing changed");
    outbox.add(prompt("p1", "s", late, Vec::new()), late).unwrap();
    assert_eq!(outbox.entries().len(), MOST_ENTRIES, "one of the same id is replaced");
    let mut large = prompt("large", "t", late, Vec::new());
    if let Action::Prompt { text, .. } = &mut large.command.action {
        *text = "x".repeat(MOST_BYTES);
    }
    assert_eq!(Outbox::default().add(large, late), Err(Full));
}

#[test]
fn a_prompt_that_could_not_go_stays_until_its_row_showed_it_and_a_week_passed() {
    let folder = folder("prune");
    let path = folder.join("outbox.json");
    let mut outbox = Outbox::default();
    outbox.add(prompt("a", "s", 0.0, Vec::new()), 0.0).unwrap();
    write_atomic(&path, &outbox.encode()).unwrap();
    let years = 1000.0 * HELD_FOR_MS;
    assert!(
        Outbox::load(&path, years).unwrap().get("a").is_some(),
        "never seen, never dropped"
    );
    assert!(outbox.seen(&["a".into()]));
    assert!(!outbox.seen(&["a".into()]), "seen once");
    write_atomic(&path, &outbox.encode()).unwrap();
    assert!(Outbox::load(&path, HELD_FOR_MS).unwrap().get("a").is_some());
    assert!(Outbox::load(&path, HELD_FOR_MS + 1.0).unwrap().get("a").is_none());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn sending_anew_swaps_the_old_prompt_for_its_successor_in_one_change() {
    let mut outbox = Outbox::default();
    outbox.add(prompt("old", "s", 1.0, Vec::new()), 0.0).unwrap();
    outbox.note("old", Note::Unclear);
    let replaced = outbox.swap(Some("old"), prompt("new", "s", 2.0, Vec::new())).unwrap();
    assert_eq!(replaced.as_ref().map(|entry| entry.command.id.as_str()), Some("old"));
    assert_eq!(ids(outbox.entries()), ["new"], "both never wait at once, nor neither");
    outbox.unswap("new", replaced);
    assert_eq!(
        ids(outbox.entries()),
        ["old"],
        "the successor's write failed, the old one is back"
    );
    assert_eq!(
        outbox.get("old").and_then(|entry| entry.note.clone()),
        Some(Note::Unclear)
    );
    for n in 1..MOST_ENTRIES {
        outbox.add(prompt(&format!("p{n}"), "t", 3.0, Vec::new()), 0.0).unwrap();
    }
    assert!(
        outbox.swap(Some("old"), prompt("new", "s", 4.0, Vec::new())).is_ok(),
        "the old one's room is the new one's"
    );
    assert_eq!(
        outbox.swap(Some("gone"), prompt("more", "s", 5.0, Vec::new())),
        Err(Full)
    );
    assert!(outbox.get("new").is_some(), "a refused swap changes nothing");
}

fn listed(id: &str, tab: &str) -> crate::Session {
    crate::Session {
        id: id.into(),
        workspace: "m-w".into(),
        kind: crate::Kind::Agent,
        title: String::new(),
        detail: String::new(),
        status: crate::Status::Idle,
        agent: Some("claude".into()),
        finished: 0,
        thread: None,
        command: None,
        tab: Some(tab.into()),
    }
}

#[test]
fn a_prompt_to_a_tab_closed_elsewhere_is_refused_so_its_row_shows_and_it_becomes_a_draft() {
    let mut outbox = Outbox::default();
    outbox.add(prompt("a", "m-x7", 1.0, Vec::new()), 0.0).unwrap();
    outbox.add(prompt("b", "n-x1", 2.0, Vec::new()), 0.0).unwrap();
    outbox.readdress(&[listed("m-x7", "7"), listed("n-x1", "1")]);
    assert_eq!(
        outbox.get("a").and_then(|entry| entry.workspace.as_deref()),
        Some("m-w")
    );
    assert_eq!(outbox.get("a").and_then(|entry| entry.agent.as_deref()), Some("claude"));
    assert!(outbox.of_workspace("m-w").is_empty(), "it waits, no draft yet");
    let answering = HashSet::from(["m".to_owned()]);
    assert!(
        outbox.close_gone(&[], &HashSet::new(), "gone").is_empty(),
        "a server that does not answer closes nothing"
    );
    assert!(
        outbox.close_gone(&[listed("m-x9", "7")], &answering, "gone").is_empty(),
        "its tab is still listed"
    );
    assert_eq!(
        outbox.close_gone(&[], &answering, "gone"),
        ["a"],
        "only the answering server's"
    );
    assert_eq!(
        outbox.get("a").and_then(|entry| entry.note.clone()),
        Some(Note::Closed("gone".into()))
    );
    assert!(outbox.close_gone(&[], &answering, "gone").is_empty(), "noted once");
    let restored = outbox
        .get("a")
        .and_then(|entry| crate::prompts::Sending::restored(entry, 10.0));
    assert_eq!(
        restored,
        Some(crate::prompts::Sending::Refused("gone".into())),
        "its row says why"
    );
    assert!(
        outbox.queues(10.0).iter().all(|queue| queue[0].command.id != "a"),
        "it no longer goes"
    );
    assert_eq!(
        ids(&outbox.of_workspace("m-w")),
        ["a"],
        "the workspace shows it as a draft"
    );
    outbox.prune(HELD_FOR_MS + 2.0);
    assert!(outbox.get("a").is_some(), "unseen, it stays");
    assert!(outbox.seen(&["a".into()]));
    outbox.prune(HELD_FOR_MS + 2.0);
    assert!(outbox.get("a").is_none(), "seen, it follows the week's rule");
}

#[test]
fn a_prompt_follows_its_server_tab_to_the_session_that_has_it_now() {
    let mut outbox = Outbox::default();
    outbox.add(prompt("a", "m-a7", 1.0, Vec::new()), 0.0).unwrap();
    outbox.add(prompt("b", "m-c1", 2.0, Vec::new()), 0.0).unwrap();
    assert!(
        outbox.readdress(&[listed("m-a7", "7")]),
        "the tab is noted while its id still holds"
    );
    assert_eq!(outbox.get("a").and_then(|entry| entry.tab.as_deref()), Some("7"));
    assert!(!outbox.readdress(&[listed("m-a7", "7")]));
    assert!(
        outbox.readdress(&[listed("m-x7", "7")]),
        "a restarted server named the tab anew"
    );
    assert_eq!(outbox.get("a").and_then(Entry::session), Some("m-x7"));
    assert_eq!(
        ids(&outbox.of_thread("m-a7", Some("7"))),
        ["a"],
        "its row shows under the old id too"
    );
    assert!(!outbox.readdress(&[]), "a tab not listed leaves its prompt where it is");
    assert!(outbox.rebind("m-c1", "m-c2"));
    assert_eq!(outbox.get("b").and_then(Entry::session), Some("m-c2"));
    assert_eq!(ids(&outbox.of_session("m-c2")), ["b"]);
}

#[test]
fn a_tab_of_the_same_name_on_another_server_takes_no_prompt() {
    let mut outbox = Outbox::default();
    outbox.add(prompt("a", "m-a7", 1.0, Vec::new()), 0.0).unwrap();
    outbox.readdress(&[listed("m-a7", "7")]);
    assert!(!outbox.readdress(&[listed("n-x7", "7")]));
    assert_eq!(outbox.get("a").and_then(Entry::session), Some("m-a7"));
    assert!(outbox.of_thread("n-x7", Some("7")).is_empty());
    let answering = HashSet::from(["m".to_owned()]);
    assert_eq!(
        outbox.close_gone(&[listed("n-x7", "7")], &answering, "gone"),
        ["a"],
        "its own server no longer lists it"
    );
}

#[test]
fn a_new_thread_with_its_first_prompt_waits_in_the_outbox_by_its_workspace() {
    let mut outbox = Outbox::default();
    let entry = Entry {
        command: Command {
            id: "n".into(),
            sent: 1.0,
            action: Action::NewThread {
                workspace: "m-w".into(),
                agent: "claude".into(),
                prompt: Some("fix it".into()),
                images: Vec::new(),
            },
            spoken: false,
        },
        ..prompt("n", "", 1.0, Vec::new())
    };
    outbox.add(entry, 0.0).unwrap();
    outbox.add(prompt("p", "m-s", 2.0, Vec::new()), 0.0).unwrap();
    assert_eq!(ids(&outbox.of_workspace("m-w")), ["n"]);
    assert_eq!(outbox.get("n").map(Entry::text), Some("fix it"));
    let queues: Vec<Vec<String>> = outbox.queues(10.0).iter().map(|queue| ids(queue)).collect();
    assert_eq!(queues, [vec!["n"], vec!["p"]], "a queue of its own");
    let json = String::from_utf8(outbox.encode()).unwrap();
    let read: Outbox = serde_json::from_str(&json).unwrap();
    assert_eq!(ids(&read.of_workspace("m-w")), ["n"], "it survives a relaunch");
}

#[test]
fn a_prompt_edited_into_a_new_thread_takes_its_images_along_or_stays() {
    let folder = folder("new-thread");
    let (here, gone) = (folder.join("here.jpg"), folder.join("gone.jpg"));
    std::fs::write(&here, b"jpeg").unwrap();
    let with = |files: Vec<PathBuf>| {
        let mut entry = prompt("a", "m-s", 1.0, files);
        if let Action::Prompt { images, .. } = &mut entry.command.action {
            *images = crate::jpegs([Some("gone".to_owned()), Some("plan".to_owned())]);
        }
        entry
    };
    let both = with(vec![gone.clone(), here.clone()]);
    assert_eq!(both.for_new_thread(true), (vec![(here, Some("plan".into()))], true));
    assert_eq!(
        both.for_new_thread(false),
        (Vec::new(), false),
        "it stays with its images"
    );
    assert_eq!(with(Vec::new()).for_new_thread(false), (Vec::new(), true));
    assert_eq!(
        with(vec![gone]).for_new_thread(false),
        (Vec::new(), true),
        "nothing is left to lose"
    );
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_wait_after_failures_doubles_up_to_a_minute() {
    let waits: Vec<u64> = (0..8).map(|n| backoff(n).as_secs()).collect();
    assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60, 60]);
}

#[test]
fn the_sweep_keeps_the_images_still_needed_and_those_just_attached() {
    let folder = folder("sweep");
    let (kept, orphan) = (folder.join("kept.jpg"), folder.join("orphan.jpg"));
    std::fs::write(&kept, b"jpeg").unwrap();
    std::fs::write(&orphan, b"jpeg").unwrap();
    sweep(&folder, &HashSet::from([kept.clone()]), Duration::from_secs(3600));
    assert!(orphan.exists(), "too young to go");
    sweep(&folder, &HashSet::from([kept.clone()]), Duration::ZERO);
    assert!(kept.exists() && !orphan.exists());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn an_unclear_prompt_stops_holding_up_its_thread_after_a_few_answers_until_the_user_sends_it() {
    let mut outbox = Outbox::default();
    outbox.add(prompt("a", "s", 1.0, Vec::new()), 0.0).unwrap();
    outbox.add(prompt("b", "s", 2.0, Vec::new()), 0.0).unwrap();
    let heads = |outbox: &Outbox| -> Vec<String> {
        outbox
            .queues(10.0)
            .iter()
            .map(|queue| queue[0].command.id.clone())
            .collect()
    };
    for _ in 1..UNCLEAR_TRIES {
        outbox.note("a", Note::Unclear);
        assert_eq!(heads(&outbox), ["a"], "it is asked about again first");
    }
    outbox.note("a", Note::Unclear);
    assert_eq!(heads(&outbox), ["b"], "the prompt behind it goes");
    assert_eq!(ids(&outbox.of_session("s")), ["a", "b"], "its row stays");
    assert!(outbox.again("a"));
    assert_eq!(heads(&outbox), ["a"]);
    let json = String::from_utf8(outbox.encode()).unwrap();
    assert!(!json.contains("\"unclear\":0"));
}

#[test]
fn what_is_said_to_the_central_agent_waits_until_its_server_answers() {
    let server = crate::server_target("m.1");
    let command = |id: &str, sent: f64| Command {
        id: id.into(),
        sent,
        action: Action::Say {
            server: server.clone(),
            text: format!("text of {id}"),
        },
        spoken: false,
    };
    let mut outbox = Outbox::default();
    outbox.add(Entry::new(command("a", 1_000.0), Vec::new()), 0.0).unwrap();
    outbox.add(Entry::new(command("b", 2_000.0), Vec::new()), 0.0).unwrap();
    outbox.add(prompt("c", "m.1-a1", 1_000.0, Vec::new()), 0.0).unwrap();
    let late = 1_000.0 + 100.0 * COMMAND_LIFETIME_MS;
    let queues: Vec<Vec<String>> = outbox.queues(late).iter().map(|queue| ids(queue)).collect();
    assert_eq!(queues, [["a", "b"]], "in order, while a prompt is too old by then");
    assert_eq!(outbox.get("a").map(Entry::text), Some("text of a"));
    outbox.note("a", Note::Refused("off".into()));
    assert_eq!(ids(&outbox.said_to(&server)), ["a", "b"]);
    assert!(outbox.said_to(&crate::server_target("m.2")).is_empty());
    assert_eq!(outbox.queues(late).len(), 1, "the refused one no longer goes by itself");
}

#[test]
fn what_was_said_goes_with_its_server_and_prompts_stay() {
    let say = |id: &str, prefix: &str| {
        let action = Action::Say {
            server: crate::server_target(prefix),
            text: id.into(),
        };
        let command = Command {
            id: id.into(),
            sent: 1_000.0,
            action,
            spoken: false,
        };
        Entry::new(command, Vec::new())
    };
    let mut outbox = Outbox::default();
    outbox.add(say("a", "m.1"), 0.0).unwrap();
    outbox.add(say("b", "m.2"), 0.0).unwrap();
    outbox.add(prompt("c", "m.1-a1", 1_000.0, Vec::new()), 0.0).unwrap();
    assert!(outbox.forget_said(|prefix| prefix == "m.1"));
    assert_eq!(ids(outbox.entries()), ["b", "c"]);
    assert!(!outbox.forget_said(|prefix| prefix == "m.1"));
}

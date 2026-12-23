//! A prompt is on the disk as sending, with its id, before it goes out (E475): a crash at each step, read back from
//! the file as it is then.

use std::path::Path;

use super::steering::{given_back, tab_on};
use super::*;
use crate::flow::{self, Shell};
use crate::headless::Headless;

/// The prompts the outbox `file` holds: the text, the stage and the id of each.
fn on_disk(file: &Path) -> Vec<(String, String, Option<String>)> {
    let saved: serde_json::Value = ide_core::atomic_write::read_json(file).unwrap().unwrap_or_default();
    let pending = saved["pending"].as_array().cloned().unwrap_or_default();
    (pending.iter())
        .map(|pending| {
            (
                pending["message"]["text"].as_str().unwrap_or_default().to_owned(),
                pending["stage"].as_str().unwrap_or_default().to_owned(),
                pending["command"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

/// The texts of the user's messages in the thread of the tab's session, once it shows one.
fn went(slow: &Slow, tab: &Headless) -> Vec<String> {
    loop {
        let shown = shown(slow, tab);
        if !shown.is_empty() || slow.woken.recv_timeout(std::time::Duration::from_secs(10)).is_err() {
            return shown;
        }
    }
}

fn shown(slow: &Slow, tab: &Headless) -> Vec<String> {
    let session = tab.session().expect("a session");
    let mut registry = slow.registry.borrow_mut();
    registry.flush(session);
    let thread = registry.get(session).expect("it runs").thread();
    (thread.entries(&ide_thread::Lane::Main).iter())
        .filter_map(|entry| match &entry.kind {
            ide_thread::EntryKind::UserMessage(message) => Some(message.text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_prompt_goes_out_only_once_the_disk_holds_it_as_sending_and_a_crash_between_sends_it_under_the_same_id() {
    let dir = ide_core::testing::scratch("outbox-before-send");
    let file = dir.path().join("outbox.json");
    let slow = Slow::new();
    let tab = tab_on(&slow, file.clone());
    tab.hold_disk(true);
    tab.dispatch(message("a"));
    assert!(
        slow.ids.borrow().is_empty(),
        "nothing went out before the write is through"
    );
    assert!(
        tab.running() && tab.sending() == ["a"],
        "the tab shows it as on its way at once"
    );
    let kept = on_disk(&file);
    let [(text, stage, Some(id))] = kept.as_slice() else {
        panic!("one prompt with its id: {kept:?}");
    };
    assert_eq!((text.as_str(), stage.as_str()), ("a", "sending"));

    let copy = dir.path().join("crashed.json");
    std::fs::copy(&file, &copy).unwrap();
    let after = tab_on(&slow, copy);
    assert_eq!(
        *slow.ids.borrow(),
        [Some(id.clone())],
        "the app that starts again asks under it"
    );
    assert_eq!(
        went(&slow, &after),
        ["a"],
        "which the session never saw, so it goes out"
    );

    tab.hold_disk(false);
    assert_eq!(
        *slow.ids.borrow(),
        [Some(id.clone()), Some(id.clone())],
        "the one that lived on sends it as well"
    );
    assert_eq!(went(&slow, &tab), ["a"]);
    tab.take_feed();
    tab.resynced();
    assert!(on_disk(&file).is_empty(), "and lets go of it once it went out");
}

#[test]
fn a_queued_prompt_is_on_the_disk_at_every_point_of_its_way_out_and_several_keep_their_order() {
    let dir = ide_core::testing::scratch("outbox-queue");
    let file = dir.path().join("outbox.json");
    let slow = Slow::new();
    let tab = tab_on(&slow, file.clone());
    slow.answering.set(Answering::Later);
    tab.hold_disk(true);
    for text in ["a", "b", "c"] {
        tab.dispatch(message(text));
    }
    let stages = |file: &Path| -> Vec<(String, String)> {
        on_disk(file)
            .into_iter()
            .map(|(text, stage, _)| (text, stage))
            .collect()
    };
    let expected = |rows: &[(&str, &str)]| -> Vec<(String, String)> {
        rows.iter()
            .map(|(text, stage)| (text.to_string(), stage.to_string()))
            .collect()
    };
    assert_eq!(
        stages(&file),
        expected(&[("a", "sending"), ("b", "queued"), ("c", "queued")])
    );
    tab.hold_disk(false);
    let out = |slow: &Slow| -> Vec<String> {
        (slow.later.borrow().iter())
            .filter_map(|(command, _)| match command {
                Command::Send(prompt) => Some(prompt.message.text.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(out(&slow), ["a"]);
    slow.answer_later(|_| Ok(Reply::Done));
    tab.hold_disk(true);
    Shell::send_queued(&*tab);
    assert!(out(&slow).is_empty());
    assert_eq!(
        stages(&file),
        expected(&[("b", "sending"), ("c", "queued")]),
        "one write took it from waiting to sending"
    );
    tab.hold_disk(false);
    assert_eq!(out(&slow), ["b"]);
}

#[test]
fn a_prompt_the_disk_does_not_take_comes_back_with_the_reason_and_never_goes_out() {
    let dir = ide_core::testing::scratch("outbox-full");
    let folder = dir.path().join("outbox");
    let slow = Slow::new();
    let tab = tab_on(&slow, folder.join("outbox.json"));
    // A file where the folder belongs refuses every write, also for root.
    std::fs::write(&folder, "").unwrap();
    tab.dispatch(message("a"));
    assert!(slow.ids.borrow().is_empty());
    assert_eq!(given_back(&tab), ["a"]);
    assert!(
        tab.shown()
            .notices
            .iter()
            .any(|notice| notice.contains("Speicherplatz")),
        "{:?}",
        tab.shown()
    );
    assert!(!tab.running() && tab.sending().is_empty());
    std::fs::remove_file(&folder).unwrap();
    tab.dispatch(message("a"));
    assert_eq!(went(&slow, &tab), ["a"], "with room again it goes");
}

#[test]
fn a_prompt_whose_session_ends_before_the_disk_has_it_waits_for_the_next_one_in_its_place() {
    let dir = ide_core::testing::scratch("outbox-session-gone");
    let file = dir.path().join("outbox.json");
    let slow = Slow::new();
    let tab = tab_on(&slow, file.clone());
    tab.hold_disk(true);
    tab.dispatch(message("a"));
    tab.dispatch(message("b"));
    tab.session_rests(&crate::Sleeper {
        server: None,
        resume: "resting".into(),
    });
    assert_eq!(tab.queued(), ["a", "b"]);
    assert!(slow.ids.borrow().is_empty());
    slow.answering.set(Answering::Later);
    tab.hold_disk(false);
    assert!(tab.is_live(), "the session starts for what waits");
    let sent: Vec<_> = (slow.later.borrow().iter())
        .filter_map(|(command, _)| match command {
            Command::Send(prompt) => Some(prompt.message.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(sent, ["a"], "once, and first");
    assert_eq!(tab.queued(), ["b"]);
}

#[test]
fn a_prompt_kept_as_sending_goes_back_to_the_user_where_its_session_knows_no_ids() {
    let dir = ide_core::testing::scratch("outbox-no-ids");
    let file = dir.path().join("outbox.json");
    let slow = Slow::new();
    let tab = tab_on(&slow, file.clone());
    tab.hold_disk(true);
    tab.dispatch(message("a"));
    let copy = dir.path().join("crashed.json");
    std::fs::copy(&file, &copy).unwrap();
    let before = slow.ids.borrow().len();
    let after = super::steering::tab_with(&slow, copy.clone(), false);
    assert_eq!(slow.ids.borrow().len(), before, "nobody can tell whether it went");
    assert_eq!(given_back(&after), ["a"]);
    assert!(!after.shown().notices.is_empty());
    assert!(on_disk(&copy).is_empty());
}

#[test]
fn a_refusal_of_the_server_comes_back_with_its_reason() {
    let dir = ide_core::testing::scratch("outbox-refused");
    let slow = Slow::new();
    let tab = tab_on(&slow, dir.path().join("outbox.json"));
    slow.answering.set(Answering::Later);
    flow::deliver(&*tab, message("a"));
    let refused = || ide_session::SendError::Refused("no room on the disk".into());
    slow.answer_later(|_| Ok(Reply::Steered(Err(refused()))));
    assert_eq!(given_back(&tab), ["a"]);
    assert_eq!(tab.shown().notices, ["no room on the disk"]);
}

#[test]
fn a_prompt_stays_asked_after_though_one_that_says_the_same_went_out() {
    let dir = ide_core::testing::scratch("outbox-twins");
    let file = dir.path().join("outbox.json");
    let slow = Slow::new();
    let tab = tab_on(&slow, file.clone());
    slow.answering.set(Answering::Later);
    flow::deliver(&*tab, message("continue"));
    slow.answer_later(|_| Err(Unreached::Unanswered));
    tab.save_outbox();
    let first = on_disk(&file);
    flow::deliver(&*tab, message("continue"));
    slow.answer_later(|_| Ok(Reply::Steered(Ok(None))));
    assert_eq!(tab.unclear(), ["continue"]);
    assert_eq!(on_disk(&file), first, "the first one, under its own id");
}

#[test]
fn a_tab_whose_outbox_cannot_be_read_leaves_the_file_and_sends_nothing() {
    let dir = ide_core::testing::scratch("outbox-kept-unread");
    let file = dir.path().join("outbox.json");
    std::fs::write(&file, b"damaged").unwrap();
    let slow = Slow::new();
    let tab = tab_on(&slow, file.clone());
    let before = slow.ids.borrow().len();
    flow::deliver(&*tab, message("a"));
    assert_eq!(given_back(&tab), ["a"]);
    assert_eq!(slow.ids.borrow().len(), before);
    assert_eq!(std::fs::read(&file).unwrap(), b"damaged");
}

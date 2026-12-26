use std::{cell::RefCell, rc::Rc, sync::mpsc};

use ide_cloud::Priority;
use ide_companion::{FIELD, RECORD_TYPE, Report};

use super::*;
use crate::back::{spawn, with_state};
use crate::publishing::{ended, heartbeat, remove_again};
use crate::testing::{stage, unlinked};
use crate::upload::{Then, Upload};

/// The server connected with `reporter` and said at once whether it is `bridged`.
fn serve(cx: &Rc<State>, reporter: Reporter, bridged: bool) {
    serve_through(cx, reporter);
    bridge_answered(cx, bridged);
}

/// A reporter that keeps what it is told.
fn reporter() -> (Reporter, Rc<RefCell<Vec<Report>>>) {
    let told = Rc::new(RefCell::new(Vec::new()));
    let kept = Rc::clone(&told);
    (Rc::new(move |report| kept.borrow_mut().push(report)), told)
}

#[test]
fn a_run_keeps_its_id_and_an_open_link_names_the_prefix() {
    let cx = unlinked();
    assert_eq!(cx.run_id(), cx.run_id());
    assert_eq!(cx.prefix(), None);
    let stage = stage(Vec::new());
    let (linked, _) = stage.linked("mac");
    assert_eq!(linked.prefix().as_deref(), Some("mac"));
    linked.enabled.set(false);
    assert_eq!(linked.prefix(), None, "a link the user turned off is closed");
}

#[test]
fn the_workspaces_are_written_once_until_they_change_or_the_heartbeat_is_due() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    heartbeat(&cx);
    let first = fake.saved("mac-mac").unwrap();
    assert_eq!(fake.calls()[0].kind, RECORD_TYPE);
    assert_eq!(fake.calls()[0].priority, Priority::State);
    let json = first[0].1.text().unwrap().to_owned();
    assert_eq!(first[0].0, FIELD);
    assert!(json.contains("Test Mac"), "{json}");
    assert_eq!(*cx.upload.borrow(), Upload::UnderWay { then: Then::Nothing });
    assert!(cx.due.get().is_some());
    publish(&cx);
    assert_eq!(
        *cx.upload.borrow(),
        Upload::UnderWay { then: Then::Save },
        "a write under way has the next follow it"
    );
    cx.upload.replace(Upload::Idle);
    heartbeat(&cx);
    publish(&cx);
    assert_eq!(
        fake.calls().len(),
        1,
        "the same record before its heartbeat is not written again"
    );
    cx.last.borrow_mut().clear();
    publish(&cx);
    assert_eq!(fake.calls().len(), 2);
}

#[test]
fn turning_the_link_off_takes_this_mac_off_the_iphone() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let (told, reports) = reporter();
    cx.reporter.replace(Some(told));
    assert!(!entitled(), "a test binary carries no provisioning profile");
    set_enabled(&cx, true);
    assert!(cx.wanted.get() && !cx.enabled.get());
    assert_eq!(fake.names("delete"), ["mac-mac"]);
    assert!(reports.borrow().iter().all(|report| report.companion));
    assert!(!reports.borrow().is_empty());
    let calls = fake.calls().len();
    set_enabled(&cx, false);
    assert!(!cx.wanted.get());
    assert_eq!(fake.calls().len(), calls, "it was off already");
}

/// The request under way for the record of `cx` ended without a connection.
fn fails(cx: &Rc<State>) {
    ended(cx, Err(ide_core::explain::Explained("offline".into())), "a test");
}

#[test]
fn a_removal_that_failed_while_the_link_is_off_goes_again_after_its_pause_until_it_succeeds() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    set_enabled(&cx, false);
    assert_eq!(fake.names("delete").len(), 1);
    fails(&cx);
    remove_again(&cx);
    publish(&cx);
    assert_eq!(fake.names("delete").len(), 1, "it waits for its pause");
    cx.upload.replace(Upload::Owed { from: Instant::now() });
    remove_again(&cx);
    assert_eq!(fake.names("delete"), ["mac-mac", "mac-mac"]);
    ended(&cx, Ok(()), "a test");
    remove_again(&cx);
    publish(&cx);
    assert_eq!(fake.calls().len(), 2, "it is gone");
}

#[test]
fn a_removal_an_earlier_run_owed_goes_out_as_the_app_starts_with_the_link_off() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    cx.enabled.set(false);
    take_left(&cx, true);
    assert_eq!(fake.names("delete"), ["mac-mac"]);
    assert_eq!(cx.noted_removal.get(), Some(true));
    ended(&cx, Ok(()), "a test");
    assert_eq!(cx.noted_removal.get(), Some(false));
}

#[test]
fn a_removal_an_earlier_run_owed_is_forgotten_where_the_link_is_on() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    take_left(&cx, true);
    assert!(fake.names("delete").is_empty());
    assert_eq!(cx.noted_removal.get(), Some(false));
}

#[test]
fn an_owed_removal_is_noted_on_the_disk_until_it_succeeds() {
    let stage = stage(Vec::new());
    let (cx, _fake) = stage.linked("mac");
    switch(&cx, false);
    fails(&cx);
    assert_eq!(cx.noted_removal.get(), Some(true));
    cx.upload.replace(Upload::Owed { from: Instant::now() });
    remove_again(&cx);
    ended(&cx, Ok(()), "a test");
    assert_eq!(cx.noted_removal.get(), Some(false));
}

#[test]
fn a_removal_owed_is_dropped_once_this_app_writes_again() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let (told, _reports) = reporter();
    serve(&cx, told, true);
    fails(&cx);
    assert!(matches!(*cx.upload.borrow(), Upload::Owed { .. }));
    bridge(&cx, false);
    assert_eq!(*cx.upload.borrow(), Upload::Idle);
    publish(&cx);
    assert!(fake.saved("mac-mac").is_some());
    assert_eq!(fake.names("delete").len(), 1);
}

#[test]
fn turning_the_link_on_again_drops_an_owed_removal_unless_the_servers_bridge_writes() {
    let stage = stage(Vec::new());
    for bridged in [false, true] {
        let (cx, _fake) = stage.linked("mac");
        let (told, _reports) = reporter();
        serve(&cx, told, bridged);
        switch(&cx, false);
        fails(&cx);
        assert!(matches!(*cx.upload.borrow(), Upload::Owed { .. }));
        switch(&cx, true);
        assert_eq!(matches!(*cx.upload.borrow(), Upload::Owed { .. }), bridged);
    }
}

#[test]
fn a_link_that_is_off_keeps_its_owed_removal_when_the_bridge_stops() {
    let stage = stage(Vec::new());
    let (cx, _fake) = stage.linked("mac");
    let (told, _reports) = reporter();
    serve(&cx, told, true);
    set_enabled(&cx, false);
    fails(&cx);
    bridge(&cx, false);
    assert!(matches!(*cx.upload.borrow(), Upload::Owed { .. }));
}

#[test]
fn a_bridging_server_writes_in_this_apps_place_until_it_goes() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let (told, reports) = reporter();
    serve(&cx, told, true);
    assert!(cx.writer.borrow().is_bridged());
    assert_eq!(fake.names("delete"), ["mac-mac"], "this app's own record goes");
    assert!(cx.link().is_none());
    assert!(reports.borrow().len() >= 2, "the server hears of the windows at once");
    let heard = reports.borrow().len();
    report_now(&cx);
    assert_eq!(reports.borrow().len(), heard + 1);
    cx.reporter.replace(None);
    bridge(&cx, true);
    assert!(cx.writer.borrow().is_app(), "without a reporter there is no bridge");
    assert!(cx.link().is_some() && cx.due.get().is_none());
    report_now(&cx);
    assert_eq!(reports.borrow().len(), heard + 1, "the server went");
}

#[test]
fn a_bridge_that_starts_or_stops_after_the_server_connected_takes_over_or_hands_back() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let (told, _reports) = reporter();
    serve(&cx, told, false);
    assert!(cx.link().is_some(), "the bridge does not run yet, so the app writes");
    bridge(&cx, true);
    assert!(cx.writer.borrow().is_bridged() && cx.link().is_none());
    assert_eq!(fake.names("delete"), ["mac-mac"], "this app's own record goes");
    bridge(&cx, false);
    assert!(
        cx.writer.borrow().is_app() && cx.link().is_some(),
        "the app writes again"
    );
}

#[test]
fn a_change_has_the_workspaces_and_threads_written_a_moment_later() {
    let stage = stage(Vec::new());
    let unlinked = unlinked();
    stage.hand_out(&unlinked);
    changed(&unlinked);
    assert!(
        !unlinked.settle.pending(),
        "without a link or a server nothing is written"
    );
    let (cx, fake) = stage.linked("mac");
    changed(&cx);
    assert!(cx.settle.pending());
    thread_changed(&cx);
    assert!(fake.calls().is_empty(), "the writes follow a moment later");
    heartbeat(&cx);
    assert_eq!(
        *cx.upload.borrow(),
        Upload::Idle,
        "a write already due is not doubled by the heartbeat"
    );
}

#[test]
fn an_app_whose_server_writes_in_its_place_reserves_no_further_instance() {
    let stage = stage(Vec::new());
    let (cx, _) = stage.linked("mac");
    let (told, _reports) = reporter();
    serve(&cx, told, true);
    assert!(cx.link().is_none(), "the server writes");
    assert!(!needs_instance(&cx), "the instance it has stays its own");
}

#[test]
fn an_instance_that_could_not_be_reserved_is_tried_again() {
    let stage = stage(Vec::new());
    let (cx, _) = stage.linked("mac");
    cx.opening.set(true);
    opened(&cx, Some(Err(io::Error::other("locked"))), "iCloud.test".into());
    assert!(!cx.opening.get());
    cx.opening.set(true);
    opened(&cx, None, "iCloud.test".into());
    assert!(!cx.opening.get());
    cx.enabled.set(false);
    cx.opening.set(true);
    opened(&cx, None, "iCloud.test".into());
    assert!(!cx.opening.get(), "a link turned off meanwhile opens nothing");
}

#[test]
fn a_push_without_a_record_reads_no_commands() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    received_push(&cx, &NSDictionary::new());
    assert!(fake.calls().is_empty());
}

#[test]
fn this_mac_has_a_hardware_id_in_hex() {
    let id = host_id().unwrap();
    assert_eq!(id.len(), 32);
    assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(host_id(), Some(id), "it stays");
    let _ = computer_name();
}

#[test]
fn work_spawned_runs_on_a_thread_of_its_name() {
    let (sent, got) = mpsc::channel();
    spawn("companion-spawn", move || {
        let _ = sent.send(std::thread::current().name().map(str::to_owned));
    })
    .unwrap();
    assert_eq!(
        got.recv_timeout(Duration::from_secs(10)).unwrap().as_deref(),
        Some("companion-spawn")
    );
    let stage = stage(Vec::new());
    let (cx, _) = stage.linked("mac");
    assert_eq!(
        with_state(&cx.back(), |state| state.prefix()),
        Some(Some("mac".to_owned()))
    );
}

#[test]
fn a_server_that_went_away_is_taken_over_only_when_it_stayed_away() {
    let cx = unlinked();
    let (told, _) = reporter();
    serve(&cx, Rc::clone(&told), true);
    server_gone(&cx);
    assert!(
        cx.writer.borrow().is_bridged(),
        "the server's record stays the only one through a restart (F13)"
    );
    assert!(cx.writer.borrow().is_in_grace(1), "still away once the grace is over");
    serve(&cx, told, true);
    assert!(!cx.writer.borrow().is_in_grace(1), "back in time: nothing to take over");
}

#[test]
fn an_entry_or_notice_of_a_newer_version_is_a_neutral_line_for_the_iphone() {
    for newer in [r#"{"hologram":{"depth":3}}"#, r#"{"notice":{"foreseen":7}}"#] {
        let newer: ide_thread::EntryKind = serde_json::from_str(newer).unwrap();
        let line = view::line(3, &newer).unwrap();
        assert_eq!(line.role, ide_companion::Role::Notice);
        assert_eq!(line.text, "Dieser Eintrag braucht eine neuere Version der App.");
        assert!(line.tool.is_none() && !line.streaming);
    }
}

#[test]
fn the_app_writes_nothing_while_its_server_did_not_say_whether_it_does() {
    let stage = stage(Vec::new());
    let (cx, fake) = stage.linked("mac");
    let (told, reports) = reporter();
    serve_through(&cx, Rc::clone(&told));
    assert!(cx.link().is_none() && !reports.borrow().is_empty());
    assert!(fake.calls().is_empty(), "its record stays until the answer");
    bridge_answered(&cx, false);
    assert!(cx.link().is_some(), "the server does not write");

    serve_through(&cx, Rc::clone(&told));
    bridge(&cx, true);
    bridge_answered(&cx, false);
    assert!(
        cx.writer.borrow().is_bridged(),
        "an answer from before its bridge started changes nothing"
    );

    bridge(&cx, false);
    serve_through(&cx, told);
    server_gone(&cx);
    assert!(cx.link().is_none(), "it may have written, so the grace holds (F13)");
}

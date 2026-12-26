use std::collections::HashSet;
use std::time::Duration;

use ide_companion::prompts::{Retry, Sending, Unsent};
use ide_companion::{COMMAND_LIFETIME_MS, Session, Taken, command_record};

use super::{Submission, World};

fn ran(verdict: &[(Submission, usize, Option<Sending>)], text: &str) -> (usize, Option<Sending>) {
    let (_, ran, row) = (verdict.iter())
        .find(|(submission, _, _)| submission.text == text)
        .expect("the submission");
    (*ran, row.clone())
}

fn row(world: &World, id: &str) -> Option<Sending> {
    let rows = world.phone.rows(world.now());
    rows.get(id).map(|shown| shown.state.clone())
}

fn lifetime() -> Duration {
    Duration::from_secs_f64(COMMAND_LIFETIME_MS / 1000.0)
}

#[test]
fn a_prompt_sent_directly_runs_once_and_its_line_takes_its_row() {
    let mut world = World::new("e2e-direct", "t-direct");
    let id = world.send("first");
    assert!(world.phone.outbox.get(&id).is_none(), "the receipt settled it");
    world.read_direct();
    assert_eq!(world.phone.lines_with("first"), 1);
    assert_eq!(row(&world, &id), None, "its line took the row's place");
    assert_eq!(ran(&world.verdict(), "first"), (1, None));
}

#[test]
fn prompts_run_once_through_lost_replies_a_dead_direct_way_and_a_relaunch() {
    let mut world = World::new("e2e-delivery", "t-delivery");
    world.send("direct");
    world.net.lose = 1;
    let lost = world.send("reply lost");
    assert!(world.sky().has(&command_record(&lost)), "iCloud took it under its id");
    world.run_for(Duration::from_secs(4));
    assert!(
        world.phone.outbox.get(&lost).is_none(),
        "the bridge answered it as it ended"
    );
    assert!(!world.sky().has(&command_record(&lost)));

    world.net.direct = false;
    let cloud = world.send("through icloud");
    world.run_for(Duration::from_secs(4));
    assert!(world.phone.outbox.get(&cloud).is_none());

    world.sky().set_offline(true);
    let waits = world.send("waits in the outbox");
    assert_eq!(row(&world, &waits), Some(Sending::Failed("iCloud is offline".into())));
    world.run_for(Duration::from_secs(10));
    world.relaunch();
    assert!(world.phone.outbox.get(&waits).is_some(), "the relaunch read it back");
    world.sky().set_offline(false);
    world.run_for(Duration::from_secs(70));
    assert!(world.phone.outbox.get(&waits).is_none(), "a rest ended and it went");

    let verdict = world.verdict();
    for text in ["direct", "reply lost", "through icloud", "waits in the outbox"] {
        assert_eq!(ran(&verdict, text).0, 1, "{text}");
    }
}

#[test]
fn a_command_sent_again_after_its_receipt_leaves_no_record_behind() {
    let mut world = World::new("e2e-linger", "t-linger");
    world.net.direct = false;
    let id = world.send("answered while the app was gone");
    world.round();
    assert!(!world.sky().has(&command_record(&id)), "carried out and deleted");
    world.relaunch();
    assert!(
        world.sky().has(&command_record(&id)),
        "the relaunch sent it again under its id"
    );
    world.run_for(Duration::from_secs(4));
    assert!(world.phone.outbox.get(&id).is_none(), "the receipt settled it");
    assert!(
        !world.sky().has(&command_record(&id)),
        "the bridge deleted the repeated record rather than leaving it until it expires"
    );
    assert_eq!(ran(&world.verdict(), "answered while the app was gone").0, 1);
}

#[test]
fn an_unclear_prompt_is_reconciled_with_its_thread_and_the_queue_goes_on() {
    let mut world = World::new("e2e-unclear", "t-unclear");
    world.net.direct = false;
    world.sky().set_offline(true);
    let arrived = world.send("arrived unheard");
    world.server_runs(&arrived);
    world.unclear(&arrived);
    let behind = world.send("waits behind it");
    world.sky().set_offline(false);
    world.net.direct = true;
    world.kick();
    assert!(
        world.phone.outbox.get(&arrived).is_none(),
        "its line names it, so it counts as arrived"
    );
    assert!(world.phone.outbox.get(&behind).is_none(), "the queue went on");
    world.read_direct();
    assert_eq!(row(&world, &arrived), None, "its line carries its command");

    world.net.direct = false;
    world.sky().set_offline(true);
    let busy = world.send("still on its way");
    world.unclear(&busy);
    let next = world.send("goes on after it");
    world.sky().set_offline(false);
    world.net.direct = true;
    world.kick();
    assert_eq!(
        row(&world, &busy),
        Some(Sending::Unclear),
        "a turn runs, so it may still go out"
    );
    assert!(world.phone.outbox.get(&next).is_some(), "behind it for now");
    world.run_for(Duration::from_secs(20));
    assert!(
        world.phone.outbox.get(&next).is_none(),
        "after a few unclear answers the queue goes on"
    );
    assert_eq!(row(&world, &busy), Some(Sending::Unclear), "its row stays");
    let anew = world.send_anew(&busy);
    assert!(world.phone.outbox.get(&anew).is_none(), "sent anew, it ran");

    let verdict = world.verdict();
    for text in [
        "arrived unheard",
        "waits behind it",
        "still on its way",
        "goes on after it",
    ] {
        assert_eq!(ran(&verdict, text).0, 1, "{text}");
    }
}

#[test]
fn a_server_restart_answers_what_ran_before_and_reconciles_what_was_cut_off() {
    let mut world = World::new("e2e-restart", "t-restart");
    world.net.lose = 1;
    let before = world.send("ran before the restart");
    world.stop_server();
    world.start_server();
    world.run_for(Duration::from_secs(4));
    assert!(world.phone.outbox.get(&before).is_none(), "answered from the kept file");

    world.net.direct = false;
    world.sky().set_offline(true);
    let cut = world.send("cut off while running");
    world.crash_while_running(&cut);
    world.start_server();
    let next = world.start_agent("t-restart");
    world.phone.rebind(&next);
    let lost = world.send("lost in the crash");
    world.unclear(&lost);
    world.sky().set_offline(false);
    world.net.direct = true;
    world.kick();
    assert_eq!(
        row(&world, &cut),
        Some(Sending::Refused(
            "Die Sitzung gibt es auf dem Server nicht mehr.".into()
        )),
        "never noted before the crash, it never went (F8) and runs now, which its session gone with the restart refuses"
    );
    assert!(
        world.phone.outbox.get(&lost).is_none(),
        "the idle session lacked its line, so it ran now"
    );
    let anew = world.send_anew(&cut);
    assert!(
        world.phone.outbox.get(&anew).is_none(),
        "sent anew by the user's hand, it ran"
    );

    let verdict = world.verdict();
    for text in ["ran before the restart", "lost in the crash", "cut off while running"] {
        assert_eq!(ran(&verdict, text).0, 1, "{text}");
    }
}

#[test]
fn history_never_falls_back_between_the_direct_way_and_icloud() {
    let mut world = World::new("e2e-history", "t-history");
    world.watch();
    world.round();
    assert!(matches!(world.read_icloud(), Some(Taken::Changed(_))));
    world.send("seen directly");
    assert!(matches!(world.read_direct(), Some(Taken::Changed(_))));
    assert_eq!(world.phone.lines_with("seen directly"), 1);
    assert_eq!(
        world.read_icloud(),
        Some(Taken::Older),
        "iCloud still has the thread before"
    );
    assert_eq!(world.phone.lines_with("seen directly"), 1, "the newer stays");
    world.round();
    assert!(matches!(world.read_icloud(), Some(Taken::Changed(_))));
    assert_eq!(world.phone.lines_with("seen directly"), 1);
    assert_eq!(ran(&world.verdict(), "seen directly"), (1, None));
}

fn listed(world: &World, workspace: &str) -> Vec<Session> {
    (world.snapshot().sessions.into_iter())
        .filter(|session| session.workspace == workspace)
        .collect()
}

#[test]
fn a_screen_follows_its_thread_by_its_id_after_the_server_restarts() {
    let mut world = World::new("e2e-follow", "t-follow");
    let first = world.phone.session.clone();
    let last = (world.snapshot().sessions.into_iter())
        .find(|session| session.id == first)
        .expect("listed");
    let before: HashSet<String> = listed(&world, &last.workspace).into_iter().map(|s| s.id).collect();
    world.net.direct = false;
    world.sky().set_offline(true);
    let waits = world.send("sent to the old id");
    let stale = world.phone.begin_read();

    world.stop_server();
    world.start_server();
    let other = world.start_agent("t-other");
    let next = world.start_agent("t-follow");
    let now = listed(&world, &last.workspace);
    let followed = ide_companion::followed_thread::successor(&last, &before, &now, true);
    assert_eq!(
        followed.as_deref(),
        Some(next.as_str()),
        "by its thread id, not {other}"
    );
    world.phone.rebind(&next);
    world.net.direct = true;
    let json = "{}".to_owned();
    assert_eq!(
        world.take(&stale, json),
        None,
        "a read begun before the rebind is dropped"
    );

    world.sky().set_offline(false);
    world.kick();
    assert!(
        matches!(row(&world, &waits), Some(Sending::Refused(_))),
        "the old id names nothing now"
    );
    assert_eq!(world.retry(&waits), Retry::New);
    world.read_direct();
    assert_eq!(
        world.phone.lines_with("sent to the old id"),
        1,
        "in the thread it follows"
    );
    assert_eq!(ran(&world.verdict(), "sent to the old id"), (1, None));
}

#[test]
fn a_prompt_that_cannot_go_in_time_shows_as_not_sent_also_after_a_relaunch() {
    let mut world = World::new("e2e-expiry", "t-expiry");
    world.net.direct = false;
    world.sky().set_offline(true);
    let late = world.send("never got out");
    world.advance(lifetime());
    world.step(Duration::from_secs(2));
    assert_eq!(row(&world, &late), Some(Sending::Unsent(Unsent::Expired)));
    assert!(world.phone.outbox.queues(world.now()).is_empty(), "it no longer goes");
    world.relaunch();
    assert_eq!(
        row(&world, &late),
        Some(Sending::Unsent(Unsent::Expired)),
        "the row came back"
    );
    assert_eq!(world.retry(&late), Retry::Unsent(Unsent::Expired));
    assert_eq!(
        ran(&world.verdict(), "never got out"),
        (0, Some(Sending::Unsent(Unsent::Expired)))
    );
}

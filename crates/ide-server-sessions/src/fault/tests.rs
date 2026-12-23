//! Faults of the network and restarts of the app with the server running on (E435).

use std::sync::mpsc;

use ide_agent_host::reach::Link;
use ide_session::{Command, HandleCall, Reply, SessionId};
use ide_ui_agent_model::headless::Headless;

use super::super::lane::{self, DEPTH, Lanes, Refused};
use super::super::way::Way;
use super::{WAIT, World, message};

/// Whether `text` left `tab` as gone out: no longer queued, unclear or on its way, and not given back.
pub(super) fn gone_out(tab: &Headless, text: &str) -> bool {
    let has = |texts: Vec<String>| texts.iter().any(|t| t == text);
    !has(tab.queued())
        && !has(tab.unclear())
        && !has(tab.sending())
        && !tab.shown().given_back.iter().any(|m| m.text == text)
}

/// Sends `text` in the first tab once it rests, and waits until it rests again.
fn send_resting(world: &mut World, text: &str) {
    world.send(text);
    world.settle("the turn to end", |world| {
        !world.tab().running() && !world.tab().handed()
    });
}

#[test]
fn a_prompt_whose_reply_is_lost_or_late_runs_once_and_counts_as_delivered() {
    let mut world = World::new("fault-lost");
    send_resting(&mut world, "plain");
    world.net.lose(1);
    send_resting(&mut world, "reply lost");
    world.net.delay(1);
    send_resting(&mut world, "call late");
    assert_eq!(world.net.deliver_late(), 1);
    world.settle_all();
    world.verdict(&["plain", "reply lost", "call late"]);
    for text in ["plain", "reply lost", "call late"] {
        assert!(gone_out(&world.tab(), text), "{text}");
        assert_eq!(
            world.agent.prompted(text),
            1,
            "{text} ran once, the late copy not again"
        );
    }
}

#[test]
fn a_prompt_cut_off_after_it_went_out_stays_unclear_and_the_reconnect_settles_it() {
    let mut world = World::new("fault-cut");
    world.net.cut_after_next();
    world.send("cut off");
    assert_eq!(
        world.tab().unclear(),
        ["cut off"],
        "it went out, so a closed connection leaves it unclear rather than refused"
    );
    world.cut();
    world.send("typed while cut");
    assert_eq!(world.tab().queued(), ["typed while cut"], "it waits in the queue");
    world.verdict(&["cut off", "typed while cut"]);
    world.reconnect();
    assert_eq!(world.tab().link(), Link::Here);
    world.settle_all();
    world.verdict(&["cut off", "typed while cut"]);
    assert!(gone_out(&world.tab(), "cut off") && gone_out(&world.tab(), "typed while cut"));
}

#[test]
fn the_history_converges_on_the_servers_thread_after_lost_reads() {
    let mut world = World::new("fault-gaps");
    send_resting(&mut world, "first");
    world.send("second");
    world.net.lose_reads(1);
    world.read_all();
    world.settle_all();
    send_resting(&mut world, "third");
    world.settle_all();
    assert!(
        world.gaps >= 1,
        "the lost batch showed as a gap and was read whole (F19)"
    );
    assert!(world.converged(&world.tab()));
    world.verdict(&["first", "second", "third"]);
}

#[test]
fn a_relaunched_app_asks_after_its_unclear_prompts_and_sends_its_queue() {
    let mut world = World::new("fault-app");
    world.net.lose(super::super::calls::ASKS + 1);
    world.send("unclear before");
    assert_eq!(world.tab().unclear(), ["unclear before"]);
    world.settle("the unclear prompt to end its turn", |world| {
        world.agent.prompted("unclear before") == 1
    });
    world.tab().dispatch(message("cut off mid-send", Vec::new()));
    assert_eq!(
        world.tab().sending(),
        ["cut off mid-send"],
        "on the disk before it goes"
    );
    world.relaunch();
    world.settle_all();
    world.cut();
    world.send("queued before");
    world.net.connect(&world.server().endpoint.clone());
    world.relaunch();
    world.settle_all();
    for text in ["unclear before", "cut off mid-send", "queued before"] {
        assert!(gone_out(&world.tab(), text), "{text}");
    }
    world.verdict(&["unclear before", "cut off mid-send", "queued before"]);
    for text in ["unclear before", "cut off mid-send", "queued before"] {
        assert_eq!(world.agent.prompted(text), 1, "{text}");
    }
}

#[test]
fn settings_picked_through_lost_and_late_replies_take_once_and_the_pills_show_what_runs() {
    let mut world = World::new("fault-settings");
    world.net.lose(1);
    let mode = world.handle_call(HandleCall::SetPermissionMode("plan".into()));
    let mode = mode.recv_timeout(WAIT).expect("the handle answers");
    assert!(
        mode.is_some(),
        "asked again under its id, Claude's mode switch heard its answer"
    );
    world.net.delay(1);
    let model = world.pick(Command::SetModel("claude-opus-5-5".to_owned().into()));
    assert!(matches!(model, Ok(Reply::Applied(Ok(())))), "{model:?}");
    assert_eq!(world.net.deliver_late(), 1);
    world.settle("the pills show the settings in effect", |world| {
        let shown = world.tab().thread();
        world.converged(&world.tab()) && shown.mode() == Some("plan") && shown.model() == Some("claude-opus-5-5")
    });
    assert_eq!(world.agent.asked("set_permission_mode"), 1);
    assert_eq!(world.agent.asked("set_model"), 1);
}

#[test]
fn a_session_takes_no_more_prompts_than_its_driver_holds_and_refuses_the_rest_visibly() {
    let world = World::new("fault-driver");
    world.agent.hold(true);
    let texts: Vec<String> = (0..70).map(|n| format!("held {n:02}")).collect();
    let tab = world.tab();
    for text in &texts {
        tab.hand_over(message(text, Vec::new()));
        world.pump.drain();
    }
    let refused: Vec<&String> = (texts.iter())
        .filter(|text| tab.shown().given_back.iter().any(|m| &m.text == *text))
        .collect();
    assert!(
        tab.unclear().is_empty() && tab.sending().is_empty(),
        "none unclear or on its way"
    );
    assert!(
        (5..=6).contains(&refused.len()),
        "one runs and 64 wait: {} refused",
        refused.len()
    );
    for text in &texts {
        let ran = world.agent.prompted(text);
        assert!(ran <= 1, "{text}");
        if refused.contains(&text) {
            assert_eq!(ran, 0, "{text} went back to the user");
        }
    }
}

#[test]
fn a_sessions_lane_holds_a_bounded_number_of_calls() {
    let lanes = Lanes::default();
    let session = SessionId::new(ide_wire::SERVER_SESSIONS + 1);
    let (started, running) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let first: lane::Job = Box::new(move || {
        let _ = started.send(());
        let _ = held.recv_timeout(WAIT);
        lane::Step::Done
    });
    lanes.run(session, first).expect("the lane takes the first");
    running.recv_timeout(WAIT).expect("the first runs");
    let taken = (0..DEPTH + 8)
        .map(|_| lanes.run(session, Box::new(|| lane::Step::Done)))
        .take_while(Result::is_ok)
        .count();
    assert_eq!(taken, DEPTH);
    assert_eq!(lanes.run(session, Box::new(|| lane::Step::Done)), Err(Refused::Full));
    release.send(()).expect("the first ends");
}

#[test]
fn a_feed_nobody_takes_drops_its_oldest_events_and_the_tab_still_converges() {
    let mut world = World::new("fault-feed");
    let there = world.there(&world.tab()).expect("a session");
    let open = Command::Open("idle".into());
    let Ok(Reply::Opened(Some(idle))) = world.server().direct.plain(there, &open, WAIT) else {
        panic!("a feed nobody takes");
    };
    let texts: Vec<String> = (0..BURST).map(|n| format!("burst {n:03}")).collect();
    for text in &texts {
        send_resting(&mut world, text);
    }
    let ask = ide_session::FeedAsk {
        subscriber: idle.subscriber,
        whole: false,
        generation: idle.first.mark.generation,
    };
    let taken = world.server().direct.plain(there, &Command::Read(vec![ask]), WAIT);
    let Ok(Reply::Read(read)) = taken else {
        panic!("the idle feed answers");
    };
    let [(_, Some(marked))] = &read.feeds[..] else {
        panic!("the idle feed is known");
    };
    let signals = match &marked.delta {
        ide_session::Delta::Whole(batch) => batch.signals.len(),
        ide_session::Delta::Patch { signals, .. } => signals.len(),
    };
    assert!(
        marked.mark.lost_signals > 0,
        "{BURST} turns piled up more events than a feed keeps"
    );
    assert_eq!(signals, 1024, "the feed kept as many as it may");
    world.settle_all();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    world.verdict(&texts);
}

#[test]
fn a_message_for_the_running_turn_whose_answers_are_lost_reaches_it_once_and_does_not_come_back() {
    let mut world = World::new("fault-steer");
    world.agent.hold(true);
    world.send("long work");
    world.settle("the turn to run", |world| {
        world.tab().running() && !world.tab().handed()
    });
    world.net.lose(super::super::calls::ASKS + 1);
    world.send("answer lost");
    assert_eq!(world.tab().unclear(), ["answer lost"]);
    world.heartbeat();
    assert!(gone_out(&world.tab(), "answer lost"), "the server says it went out");

    world.net.delay(super::super::calls::ASKS + 1);
    world.send("never arrived");
    assert_eq!(world.tab().unclear(), ["never arrived"]);
    world.heartbeat();
    assert!(gone_out(&world.tab(), "never arrived"), "the repeat took it there");
    assert!(world.net.deliver_late() > 0);
    let read = world.handle_call(HandleCall::SetPermissionMode("plan".into()));
    assert!(
        read.recv_timeout(WAIT).expect("the handle answers").is_some(),
        "the agent read all that went before"
    );
    for text in ["long work", "answer lost", "never arrived"] {
        assert_eq!(world.agent.prompted(text), 1, "{text}");
    }
    world.verdict(&["long work", "answer lost", "never arrived"]);
}

/// Prompts enough for their turns' events to overflow a feed that nobody takes.
const BURST: usize = 360;

#[test]
fn a_prompt_sent_right_after_a_mode_switch_waits_for_it_even_when_the_switch_is_late() {
    let mut world = World::new("fault-order");
    world.net.delay(1);
    let switched = world.handle_call(HandleCall::SetPermissionMode("plan".into()));
    world.send("in plan mode");
    assert!(switched.recv_timeout(WAIT).expect("the handle answers").is_some());
    world.settle_all();
    let (switch, prompt) = (
        world.agent.first("set_permission_mode"),
        world.agent.first("in plan mode"),
    );
    assert!(
        switch.is_some() && switch < prompt,
        "the switch {switch:?} came before the prompt {prompt:?}"
    );
    assert_eq!(world.agent.asked("set_permission_mode"), 1);
}

#[test]
fn a_mode_switch_still_unclear_after_its_asks_is_asked_after_on_the_next_heartbeat() {
    let mut world = World::new("fault-beat");
    world.net.delay(super::super::calls::ASKS);
    let lost = world.handle_call(HandleCall::SetPermissionMode("plan".into()));
    assert_eq!(lost.recv_timeout(WAIT).expect("the handle answers"), None, "unclear");
    assert_eq!(world.agent.asked("set_permission_mode"), 0, "it never arrived");
    world.handle().ask_after_unclear();
    world.drain();
    world.net.lose(super::super::calls::ASKS);
    let ran = world.handle_call(HandleCall::SetPermissionMode("default".into()));
    assert_eq!(
        ran.recv_timeout(WAIT).expect("the handle answers"),
        None,
        "it ran, its answers were lost"
    );
    world.handle().ask_after_unclear();
    world.drain();
    world.handle().ask_after_unclear();
    world.drain();
    world.settle("the pill shows the mode in effect", |world| {
        world.converged(&world.tab()) && world.tab().thread().mode() == Some("default")
    });
    assert_eq!(
        world.agent.asked("set_permission_mode"),
        2,
        "each switch reached the agent once"
    );
}

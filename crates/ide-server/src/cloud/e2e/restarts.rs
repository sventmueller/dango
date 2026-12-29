//! A server restart while an iPhone prompt with photos is on its way, at each point where a crash can cut it, on the
//! direct way and through iCloud (docs/phase-30.md, stage 5): it runs once with its photos or shows unclear on its row,
//! never twice, never lost, and the tab keeps its id. Then both ways asking again for the same unclear prompt at once
//! after a restart (C3).

use std::time::{Duration, Instant};

use ide_companion::prompts::{Retry, Sending};
use ide_companion::{Answered, command_record};

use super::super::commands::Handled;
use super::World;
use super::tabbed::photo;
use crate::hub::Hub;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    /// It never reached the server.
    BeforeBegin,
    /// The server noted its id on the disk and stopped before it noted the prompt for its agent.
    AfterBegin,
    /// The agent had it, the server stopped before it noted how it ended.
    AfterHandoff,
    /// The server answered done while the prompt waited behind a running turn.
    Queued,
    /// The server carried it out and noted so, its answer never reached the iPhone.
    BeforeReceipt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Direct,
    Icloud,
}

impl World {
    /// Has a prompt wait in session `session` behind its running turn, which those after it do not overtake; the next
    /// run of the server does not know it.
    pub(super) fn hold_queue(&self, session: u64) {
        let prompt = ide_session::Prompt::new("holds the queue");
        let held = crate::sessions::command(self.server().hub.agents(), session, ide_session::Command::Send(prompt));
        assert!(matches!(held, Some(ide_session::Reply::Sent(Ok(_)))), "{held:?}");
    }

    /// The server takes command `id`, which waits in the iPhone's outbox, as either way would: its id goes on the disk.
    pub(super) fn begin(&self, id: &str) {
        let sent = self.phone.outbox.get(id).expect("the prompt waits").command.sent;
        let once = self.server().hub.companion().once();
        let begun = once.begin(
            id,
            (sent, ide_core::clock::now_ms_f64()),
            crate::cloud::run_once::Sort::Lasting,
        );
        assert_eq!(begun, super::super::run_once::Begun::New);
    }

    /// The server takes command `id` and hands it to its agent as the direct way does, without noting how it ended.
    fn hand_over(&self, id: &str) -> Handled {
        self.begin(id);
        let entry = self.phone.outbox.get(id).expect("the prompt waits");
        let command = super::tabbed::carried(&entry.command, &entry.assets());
        let hub = &self.server().hub;
        let identity = hub.companion().identity();
        let agents = crate::sessions::running(hub.agents()).expect("the agents answer");
        let files = super::super::images::inline(&command.action);
        let images = super::super::images::attachments(&command.action, files);
        let sent = images.clone();
        let noted = (id, &command.action, sent.as_slice());
        let by = super::super::commands::By {
            key: None,
            actor: ide_thread::actor::Actor::of(ide_thread::actor::PHONE),
            sent: None,
            spoken: false,
        };
        super::super::prompt_lines::noting(hub, &identity.ids(), &agents, noted, || {
            super::super::commands::carry_out_keyed(hub, &identity, &agents, &command.action, images, &by)
        })
    }

    /// The iPhone sends what waits the way `way` goes and hears back, the server's bridge running its rounds.
    fn settle(&mut self, way: Way) {
        self.net.direct = way == Way::Direct;
        self.sky().set_offline(false);
        self.kick();
        self.run_for(Duration::from_secs(70));
    }

    /// The user taps prompt `id` again while its row shows unclear, as after an answer of the agent that came late.
    fn tap_while_unclear(&mut self, id: &str, way: Way) {
        let until = Instant::now() + Duration::from_secs(20);
        while self.phone.rows(self.now()).get(id).map(|shown| &shown.state) == Some(&Sending::Unclear) {
            assert!(Instant::now() < until, "{id} stays unclear");
            assert_eq!(self.retry(id), Retry::Again);
            self.settle(way);
        }
    }

    pub(super) fn settle_direct(&mut self) {
        self.settle(Way::Direct);
    }

    pub(super) fn settle_icloud(&mut self) {
        self.settle(Way::Icloud);
    }
}

/// A tab whose agent works on a first prompt with another waiting behind it; the iPhone, cut off, sends a prompt with
/// two photos, which waits behind both and which the
/// crash cuts at `cut`; then the server starts again and the iPhone comes back the way `way` goes. Gives the world,
/// the prompt's id and its line.
fn cut_off(cut: Cut, way: Way) -> (World, String, String) {
    let (mut world, _, tab) = World::with_tab(&format!("e2e-cut-{cut:?}-{way:?}").to_lowercase());
    world.send("works on this");
    world.hold_queue(tab.session.expect("runs"));
    world.net.direct = false;
    world.sky().set_offline(true);
    let id = world.send_with("look at these", 2);
    let line = world.submissions.last().expect("submitted").text.clone();
    match cut {
        Cut::BeforeBegin => {}
        Cut::AfterBegin => world.begin(&id),
        Cut::AfterHandoff => {
            assert_eq!(
                world.hand_over(&id),
                Handled::Done,
                "the agent has it, waiting behind the first"
            );
            world.server().hub.companion().once().flush();
        }
        Cut::Queued => world.settle(way),
        Cut::BeforeReceipt => {
            world.sky().set_offline(false);
            match way {
                Way::Direct => {
                    world.net.direct = true;
                    world.net.lose = 1;
                    world.kick();
                    assert!(world.sky().has(&command_record(&id)), "lost, it went to iCloud too");
                }
                Way::Icloud => {
                    world.sky().lose_receipts(1);
                    world.kick();
                    world.round();
                }
            }
            world.server().hub.companion().once().flush();
        }
    }
    world.crash();
    assert_eq!(
        world.tab(&tab.id).map(|kept| kept.id),
        Some(tab.id.clone()),
        "the tab keeps its id"
    );
    world.settle(way);
    (world, id, line)
}

/// The prompt cut at `cut` ran once with both its photos and its row went.
fn holds(cut: Cut, way: Way) {
    let (mut world, id, line) = cut_off(cut, way);
    world.tap_while_unclear(&id, way);
    let row = world.phone.rows(world.now()).get(&id).map(|shown| shown.state.clone());
    assert!(
        world.phone.outbox.get(&id).is_none(),
        "{cut:?} {way:?}: it was answered, row {row:?}"
    );
    let photos = [photo(&id, 0), photo(&id, 1)];
    assert_eq!(
        world.images_with("look at these"),
        photos,
        "{cut:?} {way:?}: it reached the agent once with both photos"
    );
    // The iPhone takes its row away by the line that names its command, also from a session the prompt woke.
    world.line_names(&id);
    let verdict = world.verdict();
    let (_, ran, _) = (verdict.iter()).find(|(s, _, _)| s.text == line).expect("submitted");
    assert_eq!(*ran, 1, "{cut:?} {way:?}");
}

#[test]
fn a_prompt_cut_off_before_the_server_took_it_runs_once_after_the_restart() {
    holds(Cut::BeforeBegin, Way::Direct);
    holds(Cut::BeforeBegin, Way::Icloud);
}

#[test]
fn a_prompt_whose_id_was_on_the_disk_before_it_was_noted_for_its_agent_runs_once() {
    holds(Cut::AfterBegin, Way::Direct);
    holds(Cut::AfterBegin, Way::Icloud);
}

#[test]
fn a_prompt_its_agent_had_when_the_server_died_runs_once() {
    holds(Cut::AfterHandoff, Way::Direct);
    holds(Cut::AfterHandoff, Way::Icloud);
}

#[test]
fn a_prompt_answered_done_while_it_waited_in_the_queue_survives_the_restart() {
    holds(Cut::Queued, Way::Direct);
    holds(Cut::Queued, Way::Icloud);
}

#[test]
fn a_prompt_carried_out_before_its_receipt_got_out_is_answered_after_the_restart() {
    holds(Cut::BeforeReceipt, Way::Direct);
    holds(Cut::BeforeReceipt, Way::Icloud);
}

#[test]
fn a_prompt_its_idle_agent_took_before_the_crash_does_not_run_again_once_its_tab_runs_again() {
    let (mut world, _, tab) = World::with_tab("e2e-idle-handoff");
    world.net.direct = false;
    world.sky().set_offline(true);
    let id = world.send_with("took it at once", 1);
    assert_eq!(world.hand_over(&id), Handled::Done, "the idle agent took it");
    world.server().hub.companion().once().flush();
    world.crash();
    crate::tab_calls::start(world.server().hub.work(), &tab.id, None, &crate::origin::local())
        .expect("a client starts the tab again");
    world.settle(Way::Direct);
    assert_eq!(
        world.images_with("took it at once"),
        [photo(&id, 0)],
        "it ran once, before the crash"
    );
    world.verdict();
}

#[test]
fn a_prompt_that_joined_the_running_turn_before_the_crash_does_not_run_again() {
    let (mut world, _, tab) = World::with_tab("e2e-joined-handoff");
    world.send("works on this");
    world.net.direct = false;
    world.sky().set_offline(true);
    let id = world.send_with("joined the turn", 1);
    assert_eq!(world.hand_over(&id), Handled::Done, "the busy agent took it");
    world.agent_takes(&id, tab.session.expect("runs"));
    world.server().hub.companion().once().flush();
    world.crash();
    crate::tab_calls::start(world.server().hub.work(), &tab.id, None, &crate::origin::local())
        .expect("a client starts the tab again");
    world.settle(Way::Direct);
    assert_eq!(
        world.images_with("joined the turn"),
        [photo(&id, 0)],
        "it ran once, before the crash"
    );
    world.verdict();
}

/// Command `command` the direct way on `hub`, from another thread than the bridge's.
fn direct_on(hub: &Hub, command: &ide_companion::Command) -> Answered {
    crate::cloud::direct::carry_out_now(hub, command, ide_thread::actor::Actor::of(ide_thread::actor::PHONE))
}

#[test]
fn both_ways_asking_again_for_an_unclear_prompt_at_once_run_it_once() {
    let (mut world, _, tab) = World::with_tab("e2e-both-ways");
    world.net.direct = false;
    let id = world.send_with("asked twice", 1);
    assert!(world.sky().has(&command_record(&id)), "in iCloud for the bridge");
    world.begin(&id);
    world.crash();
    let started = crate::tab_calls::start(world.server().hub.work(), &tab.id, None, &crate::origin::local())
        .expect("the tab starts idle");
    assert!(started.session.is_some());
    let entry = world.phone.outbox.get(&id).expect("waits").clone();
    let command = super::tabbed::carried(&entry.command, &entry.assets());
    let server = world.server.as_mut().expect("runs");
    let (hub, bridge) = (&server.hub, &mut server.bridge);
    let direct = std::thread::scope(|scope| {
        let direct = scope.spawn(|| direct_on(hub, &command));
        bridge.round(hub);
        direct.join().expect("the direct way answers")
    });
    assert!(
        direct.outcome == ide_companion::Outcome::Done || direct.unclear,
        "done, or unclear while the other way still ran it: {direct:?}"
    );
    world.round();
    assert!(
        world.sky().has(&ide_companion::receipt_record(&id)),
        "the bridge answers it by its next round rather than leaving it waiting"
    );
    world.settle(Way::Direct);
    assert!(world.phone.outbox.get(&id).is_none(), "settled");
    assert_eq!(
        world.images_with("asked twice"),
        [photo(&id, 0)],
        "one way ran it, once (C3)"
    );
    world.verdict();
}

//! Rejoins that fail while the connection itself holds (E456): they go again with growing pauses until the session is
//! joined, over a reconnect too, and stop once nothing is left to join; the whole threads they ask for take turns.

use super::*;

impl World {
    /// Ends the pauses of the rejoins noted for another, as their timers do; how many of them went out.
    fn pauses_over(&mut self) -> usize {
        let mut went = 0;
        for (session, _, round) in std::mem::take(&mut self.retries) {
            let due = (self.mac.agents.mirrors).with(session, |mirror| mirror.rejoin_due(round));
            if due == Some(true) && self.net.is_up() {
                went += 1;
                self.rejoin(session);
            }
        }
        went
    }

    fn pauses(&self) -> Vec<u64> {
        self.retries.iter().map(|(_, pause, _)| pause.as_secs()).collect()
    }

    /// A world whose one session could not be joined again though the connection is back.
    fn unjoined(name: &str) -> World {
        let mut world = World::new(name);
        world.settle_all();
        world.cut();
        world.net.lose_joins(1);
        world.reconnect();
        assert_eq!(world.tab().link(), Link::Lost);
        assert_eq!(world.pauses(), [1], "another is planned");
        world
    }
}

#[test]
fn a_rejoin_whose_answer_is_lost_goes_again_until_the_session_is_joined() {
    let mut world = World::unjoined("rejoin-lost");
    let there = world.there(&world.tab());
    world.send("typed while it was lost");
    assert_eq!(world.tab().queued(), ["typed while it was lost"]);
    for pause in [2, 4] {
        world.net.lose_joins(1);
        assert_eq!(world.pauses_over(), 1);
        assert_eq!(world.tab().link(), Link::Lost);
        assert_eq!(world.pauses(), [pause], "further apart");
    }
    assert_eq!(world.pauses_over(), 1);
    assert_eq!(world.tab().link(), Link::Here);
    assert!(world.pauses().is_empty(), "joined, so none follows");
    assert_eq!(world.there(&world.tab()), there);
    world.settle_all();
    world.verdict(&["typed while it was lost"]);
    assert_eq!(world.agent.prompted("typed while it was lost"), 1);
}

#[test]
fn a_rejoin_stops_once_the_tab_closed_or_the_server_has_the_session_no_more() {
    let mut world = World::unjoined("rejoin-closed");
    let local = world.mac.windows[0].local.clone();
    world.close_tab(&local);
    assert_eq!(world.pauses_over(), 0);
    let mut world = World::unjoined("rejoin-missing");
    let there = world.there(&world.tab()).expect("a session");
    world.net.end(there, WAIT);
    assert_eq!(world.pauses_over(), 1);
    assert!(world.pauses().is_empty(), "missing there, so none follows");
    assert!(
        !world.tab().is_live() && world.tab().waits(),
        "the tab starts it again when needed (F1)"
    );
}

#[test]
fn a_connection_that_went_leaves_the_rejoin_to_its_reconnect_and_the_pauses_grow_on() {
    let mut world = World::unjoined("rejoin-cut");
    world.net.lose_joins(1);
    world.pauses_over();
    assert_eq!(world.pauses(), [2]);
    world.cut();
    assert_eq!(world.pauses_over(), 0, "nothing to join over");
    world.net.lose_joins(1);
    world.reconnect();
    assert_eq!(
        world.pauses(),
        [4],
        "the connection may have ended over this very thread (E471)"
    );
    let overtaken = world.retries.clone();
    let session = world.tab().session().expect("a session");
    world.rejoin(session);
    assert_eq!(world.tab().link(), Link::Here);
    world.retries = overtaken;
    assert_eq!(
        world.pauses_over(),
        0,
        "joined meanwhile, so the old pause ends in nothing"
    );
}

#[test]
fn a_thread_the_server_has_no_room_for_now_is_asked_for_again_and_the_session_joined() {
    let mut world = World::new("rejoin-refused");
    world.settle_all();
    world.cut();
    world.net.refuse_reads(1);
    world.reconnect();
    assert_eq!(world.pauses(), [1], "refused for now, not gone (E473)");
    assert_eq!(world.pauses_over(), 1);
    assert_eq!(world.tab().link(), Link::Here);
    assert!(world.pauses().is_empty());
}

#[test]
fn the_threads_of_several_sessions_come_one_at_a_time_the_one_on_screen_first() {
    let mut world = World::bare("rejoin-turns");
    let theres: Vec<u64> = (0..3)
        .map(|_| {
            let tab = world.open_tab(None);
            world.there(&tab).expect("a session")
        })
        .collect();
    world.settle_all();
    let shown = theres[2];
    let held = world.net.turn(&ide_server_client::Front::default()).expect("a turn");
    let _ = world.net.wholes();
    let rejoins: Vec<_> = (theres.iter())
        .map(|there| {
            let (net, there) = (Arc::clone(&world.net), *there);
            let front: ide_server_client::Front = Arc::new((there == shown).into());
            let expected = net.expect_turn(&front);
            let before = mirror::Before {
                resume: None,
                keys: vec![(serde_json::from_str("1").expect("a number"), "again".into())],
                front,
            };
            std::thread::spawn(move || {
                let _expected = expected;
                calls::join_again(&*net, there, &before, false).is_ok()
            })
        })
        .collect();
    let client = world.net.client().expect("a connection");
    while client.turns().waiting() < theres.len() {
        std::thread::yield_now();
    }
    assert!(world.net.wholes().is_empty(), "each waits for its turn");
    drop(held);
    for rejoin in rejoins {
        assert!(rejoin.join().expect("a rejoin"), "joined");
    }
    let wholes = world.net.wholes();
    assert_eq!(wholes.len(), theres.len());
    assert_eq!(wholes[0].0, shown, "{wholes:?}");
    assert!(wholes.iter().all(|(_, under_way)| *under_way == 1), "{wholes:?}");
}

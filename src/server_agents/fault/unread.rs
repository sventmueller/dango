//! Reads of a session whose answer cannot be read, does not come or is refused for now (E471, E473): the app neither
//! asks again without a pause nor takes the session for ended.

use super::net::is_read;
use super::*;

impl World {
    /// How many reads of feeds went out since this was asked last.
    fn reads_out(&self) -> usize {
        self.net.heard().iter().filter(|command| is_read(command)).count()
    }

    /// The pauses before the reads that go again.
    fn read_pauses(&self) -> Vec<u64> {
        self.reads.iter().map(|(_, pause, _)| pause.as_secs()).collect()
    }

    /// News of the session comes `times` times.
    fn news_of(&mut self, times: usize) {
        for _ in 0..times {
            self.read_all();
        }
    }

    /// The user wants the first tab's session read again, as `server_agents::read_again` does.
    fn read_again(&mut self) {
        let session = self.tab().session().expect("a session");
        (self.mac.agents.mirrors).with(session, |mirror| mirror.rejoins.afresh());
        self.rejoin(session);
    }
}

#[test]
fn an_answer_the_app_cannot_read_is_asked_for_once_until_the_user_wishes_or_the_connection_is_new() {
    let mut world = World::new("unread-garbled");
    world.settle_all();
    for wish in [true, false] {
        let _ = world.net.heard();
        world.net.garble(true);
        world.news_of(5);
        assert_eq!(world.reads_out(), 1, "one ask for all the news");
        assert!(matches!(world.tab().link(), Link::Mismatch(_)), "the tab shows it");
        let text = format!("typed meanwhile {wish}");
        world.send(&text);
        assert_eq!(world.tab().queued(), [text.as_str()], "it waits in the tab");
        world.net.garble(false);
        world.news_of(5);
        assert_eq!(world.reads_out(), 0, "news alone reads nothing again");
        if wish {
            world.read_again();
        } else {
            world.cut();
            world.reconnect();
        }
        assert_eq!(world.tab().link(), Link::Here);
        world.settle_all();
        world.verdict(&[&text]);
        assert_eq!(world.agent.prompted(&text), 1);
    }
}

#[test]
fn reads_without_an_answer_go_again_further_and_further_apart_and_one_that_succeeds_ends_the_pauses() {
    let mut world = World::new("unread-lost");
    world.settle_all();
    let _ = world.net.heard();
    world.net.lose_reads(3);
    for pause in [1, 2, 4] {
        if pause > 1 {
            assert_eq!(world.read_pauses_over(), 1);
        } else {
            world.news_of(1);
        }
        assert_eq!(world.read_pauses(), [pause]);
        world.news_of(5);
        assert_eq!(world.reads_out(), 1, "news waits for the pause");
        assert_eq!(world.tab().link(), Link::Here);
    }
    assert_eq!(world.read_pauses_over(), 1);
    assert!(world.read_pauses().is_empty(), "read");
    world.net.lose_reads(1);
    world.news_of(1);
    assert_eq!(world.read_pauses(), [1], "from the shortest again");
    world.send("after the pauses");
    world.settle_all();
    world.verdict(&["after the pauses"]);
}

#[test]
fn what_the_server_refuses_for_now_is_asked_again_and_the_session_is_not_shown_as_ended() {
    let mut world = World::new("unread-refused");
    world.settle_all();
    let session = world.tab().session();
    world.net.refuse_reads(1);
    world.news_of(1);
    assert!(world.tab().is_live());
    assert_eq!(world.tab().link(), Link::Here, "full, not gone");
    assert_eq!(world.read_pauses(), [1]);
    world.net.refuse(1);
    world.send("refused at first");
    world.settle_all();
    assert_eq!(world.tab().session(), session);
    world.verdict(&["refused at first"]);
    assert_eq!(world.agent.prompted("refused at first"), 1);
}

//! A move that breaks off at every step, by either server or the way between them, never leaves two that work, and one
//! that goes on or back leaves just one.

use std::cell::Cell;

use ide_central::wire::{Call, CentralSettings, Memory};
use ide_core::testing::Scratch;
use ide_peering::wire::ArrivalStage;

use super::*;

/// Long enough to go in two pieces.
fn instructions() -> String {
    "ü🙂".repeat(50_000)
}

/// A server on a folder of its own, which can end and start again.
struct Place {
    dir: Scratch,
    secrets: Arc<ide_secrets::Memory>,
    is_born: bool,
    hub: Arc<Hub>,
    shop: String,
}

fn hub_in(dir: &Scratch, secrets: &Arc<ide_secrets::Memory>, is_born: bool) -> Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let file = dir.path().join("server-state.json");
    hub.keep_tabs(file.clone());
    crate::central::start(&hub, &file, is_born);
    crate::connectors::stand_in_with(&hub, &dir.path().join("connectors"), secrets);
    hub
}

impl Place {
    fn new(name: &str, is_born: bool) -> Place {
        let (dir, secrets) = (Scratch::new(name), Arc::default());
        let hub = hub_in(&dir, &secrets, is_born);
        let folder = dir.path().join("shop");
        std::fs::create_dir_all(&folder).expect("a folder");
        let shop = hub.tabs().list_for_test(&folder, true);
        Place {
            dir,
            secrets,
            is_born,
            hub,
            shop,
        }
    }

    fn again(&mut self) {
        self.hub = hub_in(&self.dir, &self.secrets, self.is_born);
    }

    fn call<T: DeserializeOwned>(&self, call: Call) -> Result<T, Refusal> {
        crate::central::answer(&self.hub, call).map(|content| content.read().expect("the answer"))
    }

    fn instruct(&self, text: &str) -> Result<Memory, Refusal> {
        self.call(Call::SetInstructions { text: text.into() })
    }

    fn told(&self) -> String {
        let memory: Memory = self.call(Call::Memory { search: String::new() }).expect("read");
        memory.instructions
    }

    fn is_on(&self) -> bool {
        self.hub.central().is_on()
    }

    fn sealed(&self) -> usize {
        let entries = std::fs::read_dir(self.dir.path()).expect("the folder");
        let names = entries.map(|entry| entry.expect("an entry").file_name().into_string().expect("a name"));
        names
            .filter(|name| name.starts_with("server-central") && !name.ends_with(".json") && !name.ends_with(".bak"))
            .count()
    }
}

/// Where the way between the servers ends.
#[derive(Clone, Copy)]
struct Break {
    /// Before how many steps.
    at: usize,
    /// Whether the step arrives and only its answer is lost.
    arrives: bool,
}

/// The server `a` with a central workspace and `b` without one.
struct Two {
    a: Place,
    b: Place,
}

impl Two {
    fn new(name: &str) -> Two {
        let two = Two {
            a: Place::new(&format!("{name}-a"), true),
            b: Place::new(&format!("{name}-b"), false),
        };
        two.a.instruct(&instructions()).expect("kept");
        two
    }

    fn both_again(&mut self) {
        self.a.again();
        self.b.again();
    }

    fn active(&self) -> usize {
        usize::from(self.a.is_on()) + usize::from(self.b.is_on())
    }

    /// Has the user begin the move, or go on with the one that broke off; its id.
    fn begin(&self) -> String {
        let id = (central::place(&self.a.hub).leaves).map(|leaves| leaves.id);
        central::expect(&self.b.hub, "a", id.as_deref(), vec![self.b.shop.clone()]).expect("awaited");
        let id = central::place(&self.b.hub).arrives.expect("awaited").id;
        central::leave(&self.a.hub, "b", &id).expect("stopped");
        id
    }

    /// Brings it over a way that ends at `broken`; whether it came that far.
    fn bring(&self, id: &str, broken: Option<Break>) -> bool {
        let steps = Cell::new(0);
        let is_gone = Cell::new(false);
        let there = |step: MoveStep| {
            let lost = || failed("the way broke off");
            let is_here = broken.filter(|broken| broken.at == steps.get());
            steps.set(steps.get() + 1);
            if is_gone.get() {
                return Err(lost());
            }
            let answer = |step| asked(&self.b.hub, "a", id, step);
            match is_here {
                None => answer(step),
                Some(broken) => {
                    is_gone.set(true);
                    if broken.arrives {
                        answer(step).expect("taken");
                    }
                    Err(lost())
                }
            }
        };
        let done = bring(&self.a.hub, id, || Ok(there));
        assert!(done.is_ok() || is_gone.get(), "{done:?}");
        is_gone.get()
    }

    /// The servers find each other again.
    fn meet(&self) {
        finish(&self.a.hub, "b", &|id, step| asked(&self.b.hub, "a", id, step).ok());
        finish(&self.b.hub, "a", &|id, step| asked(&self.a.hub, "b", id, step).ok());
        let claims = heard(&self.b.hub, "a", central::claim(&self.a.hub));
        central::hear(&self.a.hub, "b", claims);
    }
}

/// Breaks a move off at `broken`, has both servers start again where `ends`, and lets the user go on or `back`; whether
/// the move had that many steps.
fn broken_off(broken: Break, ends: bool, back: bool) -> bool {
    let mut two = Two::new("linked-moving-break");
    let id = two.begin();
    let broke = two.bring(&id, Some(broken));
    if ends {
        two.both_again();
    }
    let has_gone = !two.a.hub.central().right().expect("kept").is_here();
    assert!(two.active() <= usize::from(has_gone), "at most one works");
    assert!(two.a.instruct("too late").is_err(), "the old one takes nothing");
    if !broke {
        two.meet();
        assert!(!two.a.is_on() && two.b.is_on());
        return false;
    }
    two.meet();
    let expected = if has_gone {
        &two.b
    } else if back {
        central::stop(&two.a.hub, |_| false).expect("nothing was handed over");
        two.meet();
        &two.a
    } else {
        let id = two.begin();
        assert!(!two.bring(&id, None));
        &two.b
    };
    two.meet();
    assert_eq!(two.active(), 1, "one works after {} steps", broken.at);
    assert!(expected.is_on());
    assert_eq!(expected.told(), instructions());
    expected.instruct("on it goes").expect("it takes something again");
    let is_left = usize::from(!expected.is_born);
    assert_eq!(two.a.sealed(), 1, "its own or the old copy");
    assert_eq!(
        two.b.sealed(),
        is_left,
        "nothing is left of a move that came to nothing"
    );
    true
}

#[test]
fn broken_off_anywhere_at_most_one_works_and_one_after_going_on_or_back() {
    for arrives in [false, true] {
        for (ends, back) in [(false, false), (false, true), (true, false), (true, true)] {
            let steps = (0..100).take_while(|at| broken_off(Break { at: *at, arrives }, ends, back));
            assert!(steps.count() >= 6, "begins, the pieces, ended and handed over");
        }
    }
}

#[test]
fn a_moved_one_sees_what_the_user_chose_there_and_leaves_an_old_copy() {
    let two = Two::new("linked-moving-whole");
    let before: CentralSettings = two.a.call(Call::CentralSettings {}).expect("read");
    let diary = two.b.dir.path().join("diary");
    std::fs::create_dir_all(&diary).expect("a folder");
    two.b.hub.tabs().list_for_test(&diary, true);
    let id = two.begin();
    assert!(!two.bring(&id, None));

    let after: CentralSettings = two.b.call(Call::CentralSettings {}).expect("read");
    assert_eq!((after.central, after.on), (before.central, true));
    let seen: Vec<_> = after.choices.iter().filter(|choice| choice.visible).collect();
    assert_eq!(seen.len(), 1, "only what was chosen: {seen:?}");
    assert_eq!(seen.first().map(|choice| &choice.workspace), Some(&two.b.shop));
    let (old, new) = (central::place(&two.a.hub), central::place(&two.b.hub));
    assert_eq!(new.here.map(|here| (here.mark.number, here.used)), Some((2, true)));
    let went = old.went.expect("it went");
    assert_eq!((went.to.as_str(), went.told), ("b", true));
    assert!(old.here.is_none() && old.old_until.is_some());
    let on = Call::SwitchCentral { on: true };
    assert!(two.a.call::<CentralSettings>(on).is_err(), "not by the switch either");

    central::drop_old(&two.a.hub).expect("deleted");
    assert_eq!((two.a.sealed(), two.b.sealed()), (0, 1));
    let key = ide_secrets::SecretStore::get(&*two.a.secrets, "server-central.key").expect("a store");
    assert!(key.is_none(), "its key went with it");
}

#[test]
fn it_can_come_back() {
    let two = Two::new("linked-moving-back");
    let id = two.begin();
    two.bring(&id, None);
    let back = Two { a: two.b, b: two.a };
    let id = back.begin();
    assert!(!back.bring(&id, None));
    assert!(back.b.is_on() && !back.a.is_on());
    assert_eq!(back.b.told(), instructions());
    assert_eq!(central::place(&back.b.hub).here.map(|here| here.mark.number), Some(3));
}

#[test]
fn a_server_nobody_named_brings_nothing_and_ends_nothing() {
    let two = Two::new("linked-moving-stranger");
    let id = two.begin();
    let begins = |central: &str| MoveStep::Begins {
        form: carry::FORM,
        central: central.into(),
        number: 9,
        files: 1,
        bytes: 1,
        digest: "d".into(),
    };
    let handed = || MoveStep::HandedOver { digest: "d".into() };
    for (from, id) in [("stranger", id.as_str()), ("a", "other")] {
        let refused = asked(&two.b.hub, from, id, begins("c")).expect_err("refused");
        assert!(refused.is(NOT_ALLOWED));
        assert!(asked(&two.b.hub, from, id, handed()).is_err());
    }
    let stands = asked(&two.a.hub, "stranger", &id, MoveStep::Stands {}).expect("answered");
    assert_eq!((stands.stands, stands.digest), (MoveStands::Over, None));

    let too_much = MoveStep::Begins {
        form: carry::FORM,
        central: "c".into(),
        number: 2,
        files: 1,
        bytes: carry::BYTES + 1,
        digest: "d".into(),
    };
    assert!(asked(&two.b.hub, "a", &id, too_much).is_err());
    asked(&two.b.hub, "a", &id, begins("c")).expect("taken");
    let piece = |at: u64, content: &[u8]| MoveStep::Piece {
        name: "memory".into(),
        size: 1,
        hash: carry::hash(b"x"),
        at,
        content: STANDARD.encode(content),
    };
    for (at, content) in [(1, b"x".as_slice()), (0, b"xx"), (0, b"y")] {
        assert!(asked(&two.b.hub, "a", &id, piece(at, content)).is_err());
    }
    assert!(asked(&two.b.hub, "a", &id, handed()).is_err(), "it never came whole");
    assert_eq!(two.active(), 0);
}

#[test]
fn two_that_have_one_both_hold_until_the_user_decides() {
    let (a, b) = (
        Place::new("linked-moving-clash-a", true),
        Place::new("linked-moving-clash-b", true),
    );
    let mut two = Two { a, b };
    two.a.instruct("of a").expect("kept");
    two.meet();
    assert!(two.a.is_on() && !two.b.is_on(), "an unused one gives way");
    central::hear(&two.b.hub, "a", CentralClaim::default());
    two.b.instruct("of b").expect("kept");
    assert_eq!(two.active(), 2, "they have not met since");
    two.meet();
    assert_eq!(two.active(), 0);
    two.both_again();
    assert_eq!(two.active(), 0, "a start decides nothing");
    assert!(two.a.instruct("more").is_err() && two.b.instruct("more").is_err());
    assert_eq!(two.a.told(), "of a", "it can still be read");

    central::give_up(&two.b.hub).expect("decided");
    two.meet();
    assert!(two.a.is_on() && !two.b.is_on());
    assert_eq!((two.a.told().as_str(), two.b.sealed()), ("of a", 1));
    assert!(central::give_up(&two.a.hub).is_err(), "it is the only one");
}

#[test]
fn what_came_whole_from_a_server_that_is_gone_begins_by_the_users_word_alone() {
    let two = Two::new("linked-moving-gone");
    let id = two.begin();
    // What it begins with, the settings, two pieces and that this is all.
    assert!(two.bring(&id, Some(Break { at: 4, arrives: true })));
    let arrives = central::place(&two.b.hub).arrives;
    assert_eq!(arrives.map(|arrives| arrives.stage), Some(ArrivalStage::Whole));
    assert!(central::stop(&two.b.hub, |_| false).is_err(), "only the old one knows");
    assert_eq!(two.active(), 0);
    // The two are not connected here, as after the user disconnected them.
    step(&two.b.hub, CentralStep::Begin { arrived: true }).expect("the user's word");
    assert!(two.b.is_on());
    assert_eq!(two.b.told(), instructions());
}

#[test]
fn a_new_one_begins_only_where_there_is_none() {
    let two = Two::new("linked-moving-new");
    two.meet();
    let begin = || step(&two.b.hub, CentralStep::Begin { arrived: false });
    assert!(begin().is_err(), "the other one has one");
    central::part(&two.b.hub, "a").expect("noted");
    let place = begin().expect("begun");
    assert!(place.here.is_some_and(|here| here.on && !here.used));
    let settings: CentralSettings = two.b.call(Call::CentralSettings {}).expect("read");
    assert!(
        settings.choices.iter().all(|choice| !choice.visible),
        "it sees nothing yet"
    );
    assert!(step(&two.a.hub, CentralStep::Begin { arrived: false }).is_err());
}

use super::*;

const NOW: u64 = 1_000_000;

/// The rights of two connected servers, `a` with the central workspace.
struct Two {
    folder: ide_core::testing::Scratch,
    a: Right,
    b: Right,
}

impl Two {
    fn new() -> Two {
        let folder = ide_core::testing::scratch("central-right");
        let open = |name: &str, is_born| Right::open(folder.path().join(name), is_born).unwrap();
        let (a, b) = (open("a", true), open("b", false));
        Two { folder, a, b }
    }

    /// Both servers end and start again.
    fn again(&mut self) {
        self.a = Right::open(self.folder.path().join("a"), true).unwrap();
        self.b = Right::open(self.folder.path().join("b"), false).unwrap();
    }

    fn active(&self) -> usize {
        usize::from(self.a.is_active()) + usize::from(self.b.is_active())
    }

    fn begin(&mut self, id: &str) {
        let target = ("a", vec!["p".to_owned()]);
        self.b.expect(target, (None, id.into()), false, NOW).unwrap();
        self.a.leave("b", id).unwrap();
    }

    fn bring(&mut self, id: &str) {
        self.b.arrives("a", id, load("d")).unwrap();
        self.b.is_whole(id).unwrap();
    }
}

fn load(digest: &str) -> Load {
    Load {
        central: "c".into(),
        number: 2,
        files: 3,
        bytes: 30,
        digest: digest.into(),
    }
}

fn claimed(number: u64) -> Option<Claimed> {
    Some(Claimed {
        id: "other".into(),
        number,
    })
}

#[test]
fn over_an_end_at_every_step_at_most_one_works_and_one_at_last() {
    let mut two = Two::new();
    assert_eq!((two.a.is_active(), two.active()), (true, 1));
    let steps: [fn(&mut Two); 6] = [
        |two| {
            let target = ("a", vec!["p".to_owned()]);
            two.b.expect(target, (None, "m".into()), false, NOW).unwrap();
        },
        |two| two.a.leave("b", "m").unwrap(),
        |two| {
            let (folder, is_new) = two.b.arrives("a", "m", load("d")).unwrap();
            assert_eq!((folder.as_str(), is_new), ("server-central-m", true));
        },
        |two| two.b.is_whole("m").unwrap(),
        |two| two.a.hand_over("m", "d", NOW).unwrap(),
        |two| {
            assert!(two.b.begin("a", "m", "d").unwrap());
            assert!(!two.b.begin("a", "m", "d").unwrap(), "said twice, it began once");
        },
    ];
    let expected = [1, 0, 0, 0, 0, 1];
    for (step, active) in steps.iter().zip(expected) {
        step(&mut two);
        assert_eq!(two.active(), active);
        two.again();
        assert_eq!(two.active(), active, "after both ended");
    }
    assert!(two.b.is_active() && !two.a.is_here());
    assert_eq!((two.b.number(), two.b.folder()), (2, Some("server-central-m")));
    assert_eq!(two.b.began().unwrap().projects, ["p"]);
    assert!(matches!(two.a.stay(), Err(Barred::HandedOver)));
    two.a.told("m").unwrap();
    assert!(matches!(two.a.stay(), Err(Barred::NoMove)));
}

#[test]
fn going_back_ends_the_move_for_both() {
    let mut two = Two::new();
    two.begin("m");
    two.bring("m");
    assert_eq!(two.a.stage("b", "m"), Stage::UnderWay);
    assert!(matches!(two.b.drop_arrival("m", false), Err(Barred::Whole)));
    two.a.stay().unwrap();
    assert!(two.a.is_active());
    assert!(
        matches!(two.a.hand_over("m", "d", NOW), Err(Barred::NoMove)),
        "too late"
    );
    assert_eq!(two.a.stage("b", "m"), Stage::Ended);
    two.b.drop_arrival("m", true).unwrap();
    assert!(matches!(two.b.begin("a", "m", "d"), Err(Barred::NoMove)));
    assert_eq!(two.active(), 1);
}

#[test]
fn only_what_was_announced_and_came_whole_begins() {
    let mut two = Two::new();
    two.begin("m");
    assert!(two.b.arrives("stranger", "m", load("d")).is_err());
    assert!(two.b.arrives("a", "other", load("d")).is_err());
    two.b.arrives("a", "m", load("d")).unwrap();
    assert!(two.b.begin("a", "m", "d").is_err(), "not whole");
    two.begin("n");
    assert!(two.b.brings("a", "m").is_none(), "another move takes its place");
    two.bring("n");
    assert!(two.b.begin("a", "n", "else").is_err());
    assert!(two.b.begin("stranger", "n", "d").is_err());
    assert!(two.b.arriving().is_some(), "a refusal changes nothing");
    let again = two.b.arrives("a", "n", load("d")).unwrap();
    assert!(!again.1, "the same content goes on");
    assert_eq!(two.b.arriving().unwrap().stage, Arrival::Whole);
    assert!(two.b.arrives("a", "n", load("e")).unwrap().1);
    assert_eq!(two.b.arriving().unwrap().stage, Arrival::Comes);
    assert_eq!(two.a.stage("stranger", "n"), Stage::Ended);
}

#[test]
fn a_move_goes_on_under_its_id_and_a_used_one_is_not_replaced() {
    let mut two = Two::new();
    two.begin("m");
    two.b.arrives("a", "m", load("d")).unwrap();
    two.b
        .expect(("a", vec![]), (Some("m"), "n".into()), false, NOW)
        .unwrap();
    let arriving = two.b.arriving().unwrap();
    assert_eq!((arriving.id.as_str(), arriving.projects.len()), ("m", 0));
    assert!(arriving.load.is_some());
    two.b.is_whole("m").unwrap();
    let other = two.b.expect(("a", vec![]), (None, "n".into()), false, NOW);
    assert!(
        matches!(other, Err(Barred::Whole)),
        "the old one may have given up already"
    );

    let own = two.a.expect(("b", vec![]), (None, "x".into()), true, NOW);
    assert!(matches!(own, Err(Barred::Here)));
}

#[test]
fn two_that_claim_both_stop_until_one_is_given_up() {
    let mut two = Two::new();
    assert!(matches!(two.a.give_up(NOW), Err(Barred::Only)));
    assert!(two.a.hear("b", claimed(1)).unwrap());
    assert!(!two.a.hear("b", claimed(1)).unwrap(), "no news");
    two.again();
    assert!(!two.a.is_active() && two.a.is_here());
    assert!(matches!(two.a.leave("b", "m"), Err(Barred::Claimed)));
    two.a.hear("b", None).unwrap();
    assert!(two.a.is_active(), "the other gave its own up");

    two.a.hear("b", claimed(1)).unwrap();
    two.a.part("b").unwrap();
    assert!(two.a.is_active(), "no connected server any more");

    two.a.hear("b", claimed(1)).unwrap();
    two.a.give_up(NOW).unwrap();
    assert!(!two.a.is_here() && two.a.old().len() == 1);
    assert!(matches!(two.a.begin_anew("n"), Err(Barred::Claimed)));
    two.a.part("b").unwrap();
    two.a.begin_anew("n").unwrap();
    assert_eq!((two.a.is_active(), two.a.number()), (true, 2));
}

#[test]
fn an_old_copy_goes_on_a_click_or_after_its_time() {
    let mut two = Two::new();
    two.begin("m");
    two.bring("m");
    two.a.hand_over("m", "d", NOW).unwrap();
    assert_eq!(two.a.folders(), [FIRST_FOLDER]);
    two.a.prune(false, NOW + OLD - 1).unwrap();
    assert_eq!(two.a.old().len(), 1);
    two.a.prune(false, NOW + OLD).unwrap();
    assert!(two.a.folders().is_empty());

    two.b.begin("a", "m", "d").unwrap();
    two.b.prune(true, NOW).unwrap();
    assert_eq!(two.b.folders(), ["server-central-m"], "that is the one that works");

    two.a.expect(("b", vec![]), (None, "back".into()), false, NOW).unwrap();
    two.a.prune(false, NOW + AWAITED).unwrap();
    assert!(two.a.arriving().is_none(), "nobody began it");
}

#[test]
fn a_damaged_file_gives_no_right() {
    let folder = ide_core::testing::scratch("central-right-damaged");
    let file = folder.path().join("right.json");
    std::fs::write(&file, "{ torn").unwrap();
    assert!(Right::open(file, true).is_err());
}

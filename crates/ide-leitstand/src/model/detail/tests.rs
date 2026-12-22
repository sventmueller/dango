use super::*;

#[test]
fn a_merge_request_is_offered_only_for_a_branch_the_service_does_not_merge_into_by_default() {
    let ready = ForgeAccess::Ready;
    assert!(merge_request_leads_somewhere(Some("feature/x"), Some("main"), &ready));
    assert!(merge_request_leads_somewhere(Some("order/o-1"), None, &ready));
    assert!(!merge_request_leads_somewhere(Some("main"), Some("main"), &ready));
    assert!(!merge_request_leads_somewhere(
        Some("feature/x"),
        None,
        &ForgeAccess::NoRemote
    ));
    assert!(!merge_request_leads_somewhere(None, Some("main"), &ready));
}

#[test]
fn every_command_comes_back_from_its_tag() {
    for command in Command::ALL {
        assert_eq!(Command::of_tag(command.tag()), Some(command));
    }
    assert_eq!(Command::of_tag(-1), None);
}

#[test]
fn the_next_step_is_the_command_that_moves_the_order_on() {
    let only = |allowed: &'static [Command]| move |c: Command| allowed.contains(&c);
    let running = only(&[
        Command::OpenDiff,
        Command::OpenSession,
        Command::ChangeCriteria,
        Command::Abort,
    ]);
    assert_eq!(primary(&running, None), None);
    assert_eq!(
        companions(&running, None, false),
        [Command::OpenDiff, Command::OpenSession]
    );
    let acceptance = only(&[
        Command::Accept,
        Command::AcceptAsChange,
        Command::KeepBranch,
        Command::OpenDiff,
        Command::Abort,
    ]);
    assert_eq!(primary(&acceptance, None), Some(Command::Accept));
    assert_eq!(
        companions(&acceptance, None, false),
        [Command::AcceptAsChange, Command::OpenDiff]
    );
    let unread = only(&[Command::OpenDiff, Command::Abort]);
    assert_eq!(
        primary(&unread, Some(AcceptBlock::OpenDiffFirst)),
        Some(Command::OpenDiff)
    );
    assert!(companions(&unread, Some(AcceptBlock::OpenDiffFirst), false).is_empty());
    let objected = only(&[
        Command::Continue,
        Command::ChangeCriteria,
        Command::OpenSession,
        Command::Abort,
    ]);
    assert_eq!(primary(&objected, None), Some(Command::Continue));
    assert_eq!(
        companions(&objected, None, true),
        [Command::ChangeCriteria, Command::OpenSession]
    );
    assert_eq!(companions(&objected, None, false), [Command::OpenSession]);
    let checkable = only(&[
        Command::Accept,
        Command::OpenReport,
        Command::OpenTerminal,
        Command::OpenDiff,
    ]);
    assert_eq!(
        companions(&checkable, None, false),
        [Command::OpenReport, Command::OpenTerminal, Command::OpenDiff]
    );
    let built = only(&[Command::OpenReport, Command::OpenTerminal, Command::OpenDiff]);
    assert_eq!(companions(&built, None, false), [Command::OpenDiff]);
}

#[test]
fn a_tick_alone_leaves_the_model_equal_while_the_age_on_its_timeline_moves_on() {
    let factory = super::super::testing::waiting();
    let order = factory.order(&OrderId("o1".into())).expect("the factory has its order");
    let wall = factory.now().wall;
    let first = Detail::new(order, wall, Vec::new());
    let later = Detail::new(order, wall + 90_000, Vec::new());
    assert_eq!(first, later, "only the time differs");
    let words = |detail: &Detail| detail.timeline().iter().map(Stage::words).collect::<Vec<_>>();
    assert_ne!(words(&first), words(&later));
    let minute = tf("vor {}", &[&words::duration(90_000)]);
    assert!(
        words(&later).iter().any(|line| line.contains(&minute)),
        "{:?}",
        words(&later)
    );
}

#[test]
fn an_acceptance_that_stands_through_a_second_review_shows_as_passed() {
    use Station::{Acceptance, Build, Done, Intake, Review, Spec, TakeOver};
    let base_moved = [Intake, Build, Review, Acceptance, TakeOver, Review, TakeOver, Done];
    assert_eq!(passage(Acceptance, Done, &base_moved, true), Passage::Passed);
    assert_eq!(passage(Spec, Done, &base_moved, true), Passage::Skipped);
    let sent_back = [Intake, Build, Review, Acceptance, Build];
    assert_eq!(passage(Acceptance, Build, &sent_back, true), Passage::Ahead);
    assert_eq!(passage(Review, Build, &sent_back, true), Passage::Ahead);
    assert_eq!(passage(Intake, Build, &sent_back, true), Passage::Passed);
    assert_eq!(passage(TakeOver, Build, &sent_back, true), Passage::Ahead);
}

#[test]
fn a_stage_age_moves_on_at_the_next_second_and_after_a_minute_at_the_next_minute() {
    let stage = |entered: Option<u64>, read: u64| Stage {
        station: Station::Acceptance,
        passage: Passage::Current,
        head: String::new(),
        entered,
        agent: None,
        read_at: ReadAt(read),
    };
    let ms = std::time::Duration::from_millis;
    assert_eq!(stage(Some(1_000), 43_500).age_moves_in(), Some(ms(500)));
    assert_eq!(stage(Some(0), 125_000).age_moves_in(), Some(ms(55_000)));
    assert_eq!(stage(Some(0), 60_000).age_moves_in(), Some(ms(60_000)));
    assert_eq!(stage(None, 5_000).age_moves_in(), None);
}

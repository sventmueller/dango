use super::*;

#[test]
fn a_merge_request_is_offered_only_for_a_branch_the_service_does_not_merge_into_by_default() {
    let ready = ForgeAccess::Ready;
    let (main, feature) = (BranchName::new("main"), BranchName::new("feature/x"));
    assert!(merge_request_leads_somewhere(Some(&feature), Some(&main), &ready));
    assert!(merge_request_leads_somewhere(
        Some(&BranchName::new("order/o-1")),
        None,
        &ready
    ));
    assert!(!merge_request_leads_somewhere(Some(&main), Some(&main), &ready));
    for without in [ForgeAccess::NoRemote, ForgeAccess::Unknown] {
        assert!(!merge_request_leads_somewhere(Some(&feature), None, &without));
    }
    assert!(!merge_request_leads_somewhere(None, Some(&main), &ready));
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
    let factory = crate::testing::waiting();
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

#[test]
fn a_diff_that_could_not_be_read_says_so_over_the_wire_and_an_older_server_says_nothing() {
    let factory = crate::testing::waiting();
    let order = factory.order(&OrderId("o1".into())).expect("the factory has its order");
    let read = Detail::new(order, factory.now().wall, Vec::new());
    let plain = serde_json::to_value(&read).unwrap();
    assert!(plain.get("unread_diff").is_none());
    assert_eq!(serde_json::from_value::<Detail>(plain).unwrap().unread_diff(), None);
    let failed = read.with_unread_diff(Some("bad object".into()));
    let sent: Detail = serde_json::from_value(serde_json::to_value(&failed).unwrap()).unwrap();
    assert_eq!(sent.unread_diff(), Some("Der Diff ließ sich nicht lesen: bad object"));
}

#[test]
fn the_fields_of_publishing_travel_beside_the_others() {
    let factory = crate::testing::waiting();
    let order = factory.order(&OrderId("o1".into())).expect("the factory has its order");
    let detail = Detail::new(order, factory.now().wall, Vec::new());
    let sent = serde_json::to_value(&detail).unwrap();
    for field in ["outgoing", "publication", "change_url", "publish_fits", "forge"] {
        assert!(sent.get(field).is_some(), "{field} is missing: {sent}");
    }
    assert!(sent.get("publishing").is_none());
    assert_eq!(serde_json::from_value::<Detail>(sent).unwrap(), detail);
}

#[test]
fn an_order_a_newer_build_went_on_with_says_so_and_offers_only_what_shows_it() {
    let factory = crate::testing::continued_by_a_newer_build();
    let order = factory.orders().next().expect("it is shown");
    let words = crate::words::order_condition(order);
    assert!(words.contains("neueren Version"), "{words}");
    let panel = ide_factory::panel::Panel::new(&factory, ide_factory::Stamp::new(1, 1_700_000_100_000));
    let row = panel
        .groups()
        .iter()
        .find_map(|(_, rows)| rows.first())
        .expect("its row");
    assert_eq!(crate::words::row_status(row), words);
    let (enabled, _) = commands(order);
    assert!(enabled.contains(&Command::OpenTerminal), "{enabled:?}");
    for refused in [Command::Resume, Command::Continue, Command::Abort, Command::ByHand] {
        assert!(!enabled.contains(&refused), "{refused:?}");
    }
    assert!(publish_fits(order, None).is_empty());
}

#[test]
fn an_aborted_order_whose_cleanup_failed_says_why_and_offers_to_try_again() {
    let factory = crate::testing::cleanup_failed("cannot lock ref");
    let order = factory.orders().next().expect("it is kept");
    let words = crate::words::order_condition(order);
    assert!(words.contains("cannot lock ref"), "{words}");
    let (enabled, _) = commands(order);
    assert!(enabled.contains(&Command::Continue), "{enabled:?}");
    assert!(!enabled.contains(&Command::Delete), "its worktree would stay for good");
}

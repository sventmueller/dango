use std::time::Duration;

use ide_factory::event::BaseRef;
use ide_factory::ids::{BranchName, CommitHash};
use ide_factory::options::NewOrder;
use ide_factory::panel::Panel;
use ide_factory::quota::QuotaBook;
use ide_factory::workflow::rules::Rules;
use ide_factory::{Factory, Input, InputKind, OrderId, Stage, Stamp};
use ide_leitstand::model::detail::{Detail, Section};

use super::*;

const START: u64 = 1_700_000_000_000;

/// A factory with the order "o1", which came in at [`START`].
fn factory() -> Factory {
    let mut factory = Factory::new(Stage::One, Rules::default());
    let order = NewOrder {
        title: "CSV export".into(),
        goal: "Export the table as CSV.".into(),
        criteria: "- exports CSV\n".into(),
        ..NewOrder::default()
    };
    let base = BaseRef {
        branch: Some(BranchName::new("main")),
        commit: Some(CommitHash::new("c0")),
    };
    let id = OrderId("o1".into());
    let kind = InputKind::NewOrder {
        id,
        order,
        base,
        dirty: false,
    };
    factory.handle(Input::new(Stamp::new(START, START), kind));
    factory
}

/// `answer` as it reads after it crossed from the server.
fn crossed<T: Kept + serde::Serialize>(answer: &T) -> Option<T> {
    crate::calls::readable("test", serde_json::to_value(answer).unwrap())
}

fn at(ms: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(ms)
}

/// The server's answer about the order as of `ms`, with `sections` hunks in its diff.
fn detail(factory: &Factory, ms: u64, sections: usize) -> Detail {
    let section = |n: usize| Section::new(ide_factory::HunkId(n.to_string()), "src/a.rs", "@@ -1 +1 @@");
    let order = factory.order(&OrderId("o1".into())).expect("the order came in");
    Detail::new(order, ms, (0..sections).map(section).collect())
}

/// A view that reads the order at the start and again on news, at most `LIMIT` times, as the order tab does; `server`
/// answers each call.
fn settle(answers: &Answers, mut now: u64, server: impl Fn(u64) -> Detail) -> (usize, usize) {
    const LIMIT: usize = 10;
    let (mut calls, mut news) = (0, 0);
    loop {
        let (_, ask) = answers.read::<Option<Detail>>("order", at(now));
        assert!(ask, "nothing is under way");
        calls += 1;
        now += 40;
        let came = answers.keep("order", crossed(&Some(server(now))), at(now));
        assert!(!came.outdated);
        if !came.news || calls == LIMIT {
            return (calls, news);
        }
        news += 1;
    }
}

#[test]
fn an_unchanged_order_is_no_news_whenever_it_was_read_and_a_changed_one_is_once() {
    let factory = factory();
    let answers = Answers::default();
    let first = settle(&answers, START, |now| detail(&factory, now, 0));
    assert_eq!(first, (2, 1), "the first answer is news, the second says the same");
    let later = settle(&answers, START + 60_000, |now| detail(&factory, now, 0));
    assert_eq!(later, (1, 0), "a minute alone is no news and asks nothing further");
    let changed = settle(&answers, START + 120_000, |now| detail(&factory, now, 1));
    assert_eq!(changed, (2, 1));
}

#[test]
fn an_answer_that_is_no_news_still_brings_its_newer_time() {
    let factory = factory();
    let answers = Answers::default();
    let words = |read: Read<Option<Detail>>| {
        let detail = read.answer().flatten().expect("an answer");
        detail.timeline().iter().map(|stage| stage.words()).collect::<Vec<_>>()
    };
    let kept = |ms| crossed(&Some(detail(&factory, ms, 0)));
    let fresh = |ms| words(Read::Answer(Some(detail(&factory, ms, 0))));
    answers.keep("order", kept(START + 5_000), at(START + 5_000));
    let (read, _) = answers.read("order", at(START + 65_000));
    assert_eq!(words(read), fresh(START + 65_000), "its ages go on from when it came");
    assert_ne!(fresh(START + 5_000), fresh(START + 65_000));
    // The server's clock is a minute ahead of this Mac's: its own reading of the order counts.
    let came = answers.keep("order", kept(START + 130_000), at(START + 70_000));
    assert!(!came.news);
    let (read, _) = answers.read("order", at(START + 70_000));
    assert_eq!(words(read), fresh(START + 130_000));
}

#[test]
fn the_lists_of_a_folder_are_no_news_by_time_alone() {
    let factory = factory();
    let answers = Answers::default();
    let panel = |ms| Some(Panel::new(&factory, Stamp::new(ms, ms)));
    let fleet = |ms| {
        let stamp = Stamp::new(ms, ms);
        Some(ide_factory::panel::Fleet::new(
            &factory,
            &QuotaBook::default(),
            stamp,
            START,
            0,
        ))
    };
    let (first, later) = (START + 1_000, START + 90_000);
    assert!(answers.keep("panel", crossed(&panel(first)), at(first)).news);
    assert!(!answers.keep("panel", crossed(&panel(later)), at(later)).news);
    assert!(answers.keep("fleet", crossed(&fleet(first)), at(first)).news);
    assert!(!answers.keep("fleet", crossed(&fleet(later)), at(later)).news);
    let (read, _) = answers.read::<Option<Panel>>("panel", at(START + 120_000));
    let panel = read.answer().flatten().unwrap();
    assert_eq!(panel.groups()[0].1[0].runtime_ms(), 120_000, "the runtime goes on");
}

#[test]
fn a_change_while_a_question_is_under_way_asks_once_more() {
    let answers = Answers::default();
    assert_eq!(answers.read::<bool>("has", at(START)), (Read::Waiting, true));
    assert!(!answers.read::<bool>("has", at(START)).1, "one question at a time");
    answers.outdate();
    let came = answers.keep("has", Some(true), at(START));
    assert_eq!(
        came,
        Came {
            news: true,
            outdated: true
        }
    );
    assert_eq!(answers.read::<bool>("has", at(START)), (Read::Answer(true), true));
    let came = answers.keep("has", Some(true), at(START));
    assert_eq!(
        came,
        Came {
            news: false,
            outdated: false
        }
    );
}

#[test]
fn a_server_that_goes_on_giving_no_answer_is_news_once() {
    let answers = Answers::default();
    assert!(answers.keep::<bool>("has", None, at(START)).news);
    assert!(!answers.keep::<bool>("has", None, at(START)).news);
    assert_eq!(answers.read::<bool>("has", at(START)).0, Read::Unreached);
    assert!(answers.keep("has", Some(false), at(START)).news);
    answers.forget();
    assert_eq!(answers.read::<bool>("has", at(START)).0, Read::Waiting);
}

#[test]
fn an_own_change_reads_at_once_and_an_answer_from_before_it_does_not_undo_it() {
    let (answers, key) = (Answers::default(), "drafts");
    let draft = |id: &str| ide_leitstand::model::draft::Draft::new(id, 1);
    let list = |ids: &[&str]| ids.iter().map(|id| draft(id)).collect::<Vec<_>>();
    let says = |ids: &[&str]| crossed(&list(ids));
    let read = || answers.read::<Vec<ide_leitstand::model::draft::Draft>>(key, at(1)).0;
    let keep = |ids: &[&str]| answers.keep(key, says(ids), at(1));

    assert_eq!(read(), Read::Waiting);
    answers.amend(key, |drafts: &mut Vec<_>| drafts.push(draft("b")));
    assert!(keep(&["a"]).outdated, "asked before the change");
    assert_eq!(read(), Read::Waiting, "nothing is known until it is asked again");
    let _ = keep(&["a", "b"]);

    assert_eq!(read(), Read::Answer(list(&["a", "b"])));
    answers.amend(key, |drafts: &mut Vec<_>| drafts.push(draft("c")));
    let came = keep(&["a", "b"]);
    assert!(came.outdated && !came.news);
    assert_eq!(read(), Read::Answer(list(&["a", "b", "c"])));
    assert!(!keep(&["a", "b", "c"]).news);
}

#[test]
fn a_change_counts_only_against_the_question_under_way() {
    let answers = Answers::default();
    let came = |answer| answers.keep("has", answer, at(START)).outdated;
    assert!(answers.read::<bool>("has", at(START)).1);
    assert!(!came(Some(true)));
    answers.outdate();
    answers.amend("has", |has: &mut bool| *has = false);
    assert_eq!(answers.read::<bool>("has", at(START)), (Read::Answer(false), true));
    assert!(!came(Some(false)), "it was asked after both changes");
}

#[test]
fn a_question_without_an_answer_is_asked_once_more_only_where_the_orders_changed() {
    for changed in [false, true] {
        let answers = Answers::default();
        assert!(answers.read::<bool>("has", at(START)).1);
        answers.amend("has", |has: &mut bool| *has = true);
        if changed {
            answers.outdate();
        }
        let came = answers.keep::<bool>("has", None, at(START));
        assert_eq!((came.news, came.outdated), (true, changed));
    }
}

use super::*;
use ide_vt::{Size, Terminal};

/// A screen of 4 rows above which `rows` rows with a match each have scrolled.
fn screen(rows: usize) -> Own {
    let mut own = Own::new(Terminal::new(Size { columns: 30, lines: 4 }, 100_000));
    for n in 0..rows {
        own.terminal.advance(format!("row {n} needle\r\n").as_bytes());
    }
    own
}

fn begin(own: &mut Own, pattern: &str) -> Search {
    match own.find(pattern, Options::default(), false) {
        Ok(Asked::Begun(search)) => search,
        other => panic!("a new search begins, not {other:?}"),
    }
}

/// The steps of `search` up to its end, and how many there were.
fn run(own: &mut Own, search: &mut Search) -> (Step, usize) {
    let mut steps = 1;
    loop {
        match search.read(own) {
            Step::More => search.search(),
            ended => return (ended, steps),
        }
        steps += 1;
    }
}

fn found(step: Step) -> Found {
    match step {
        Step::Done(found, _) => found,
        Step::More => panic!("the search is through"),
        Step::Stale => panic!("the search still counts"),
    }
}

#[test]
fn a_search_shows_the_newest_match_and_steps_from_there_without_searching_again() {
    let mut own = screen(1_000);
    let mut search = begin(&mut own, "needle");
    let (step, steps) = run(&mut own, &mut search);
    assert_eq!(
        found(step),
        Found {
            count: 1_000,
            current: Some(999)
        }
    );
    assert!(steps > 3, "the rows come in steps: {steps}");
    assert_eq!(own.selected_text().as_deref(), Some("needle"));
    for (forward, current) in [(false, 998), (true, 999), (true, 0), (false, 999)] {
        let Ok(Asked::Shown(shown)) = own.find("needle", Options::default(), forward) else {
            panic!("the matches are known");
        };
        assert_eq!(shown.current, Some(current));
    }
    assert_eq!(own.search_lines().len(), 1_000);
}

#[test]
fn steps_asked_for_while_the_search_runs_count_from_its_first_match() {
    let mut own = screen(1_000);
    let mut search = begin(&mut own, "needle");
    assert!(matches!(search.read(&mut own), Step::More));
    search.search();
    for _ in 0..2 {
        let asked = own.find("needle", Options::default(), false);
        assert!(matches!(asked, Ok(Asked::Joined)));
    }
    assert_eq!(found(run(&mut own, &mut search).0).current, Some(997));
}

#[test]
fn another_pattern_or_the_end_of_the_search_makes_one_on_its_way_stale() {
    let mut own = screen(1_000);
    let mut first = begin(&mut own, "needle");
    assert!(matches!(first.read(&mut own), Step::More));
    let mut second = begin(&mut own, "row 7 ");
    assert!(matches!(first.read(&mut own), Step::Stale));
    assert_eq!(found(run(&mut own, &mut second).0).count, 1);

    let mut third = begin(&mut own, "needle");
    own.end_find();
    assert!(matches!(third.read(&mut own), Step::Stale));
    assert!(own.search_lines().is_empty() && own.selection.is_none());

    let mut fourth = begin(&mut own, "needle");
    let wrong = Options {
        regex: true,
        ..Options::default()
    };
    assert!(own.find("(", wrong, false).is_err());
    assert!(matches!(fourth.read(&mut own), Step::Stale));
}

#[test]
fn only_the_one_who_asked_last_hears_of_a_running_search() {
    let mut own = screen(10);
    let mut search = begin(&mut own, "needle");
    let (tell, told) = std::sync::mpsc::channel();
    for name in ["first", "last"] {
        let tell = tell.clone();
        let hears: Hears = Box::new(move |found| tell.send((name, found.count)).unwrap());
        assert!(own.find.tell(hears).is_ok());
    }
    let Step::Done(found, Some(hears)) = run(&mut own, &mut search).0 else {
        panic!("someone waits for the search");
    };
    hears(found);
    assert_eq!(told.try_iter().collect::<Vec<_>>(), [("last", 10)]);
    assert!(own.find.tell(Box::new(|_| ())).is_err(), "no search runs any more");
}

#[test]
fn a_change_of_size_starts_the_search_anew_with_the_rows_new_numbers() {
    let mut own = screen(1_000);
    let mut search = begin(&mut own, "needle");
    assert!(matches!(search.read(&mut own), Step::More));
    search.search();
    own.resize(Size { columns: 8, lines: 4 });
    let shown = found(run(&mut own, &mut search).0);
    assert_eq!((shown.count, shown.current), (1_000, Some(999)));
    assert_eq!(own.selected_text().as_deref(), Some("needle"));
}

#[test]
fn an_empty_pattern_finds_nothing_at_once() {
    let mut own = screen(10);
    let mut search = begin(&mut own, "needle");
    let _ = run(&mut own, &mut search);
    let asked = own.find("", Options::default(), false);
    assert!(matches!(
        asked,
        Ok(Asked::Shown(Found {
            count: 0,
            current: None
        }))
    ));
    assert!(own.search_lines().is_empty() && own.selection.is_none());
}

#[test]
fn stepping_goes_around_both_ends() {
    assert_eq!(stepped(0, -1, 3), 2);
    assert_eq!(stepped(2, 1, 3), 0);
    assert_eq!(stepped(1, 7, 3), 2);
    assert_eq!(stepped(1, -7, 3), 0);
    assert_eq!(stepped(0, 5, 1), 0);
}

#[test]
fn known_matches_and_the_selection_do_not_outlive_a_change_of_size() {
    let mut own = screen(1_000);
    let mut search = begin(&mut own, "needle");
    let _ = run(&mut own, &mut search);
    own.resize(Size { columns: 30, lines: 4 });
    assert_eq!(own.selected_text().as_deref(), Some("needle"), "the size is the same");
    own.resize(Size { columns: 8, lines: 4 });
    assert!(own.selection.is_none() && own.search_lines().is_empty());
    let mut again = begin(&mut own, "needle");
    assert_eq!(found(run(&mut own, &mut again).0).count, 1_000);
    assert_eq!(own.selected_text().as_deref(), Some("needle"));
}

#[test]
fn past_the_most_matches_the_newest_ones_are_kept() {
    let mut own = screen(10_050);
    let mut search = begin(&mut own, "needle");
    let _ = found(run(&mut own, &mut search).0);
    let line = own.selection.as_ref().map(|selection| selection.start.0.line);
    assert_eq!(line, Some(10_049), "the last row with a match");
}

#[test]
fn known_matches_do_not_carry_over_to_the_alternate_screen() {
    let mut own = screen(1_000);
    let mut search = begin(&mut own, "needle");
    let _ = run(&mut own, &mut search);
    own.terminal.advance(b"\x1b[?1049h\x1b[Hone needle");
    assert!(own.search_lines().is_empty(), "the rows are the main screen's");
    let mut again = begin(&mut own, "needle");
    assert_eq!(found(run(&mut own, &mut again).0).count, 1);
}

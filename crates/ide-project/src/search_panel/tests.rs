use super::*;
use crate::Preview;

fn query(text: &str) -> SearchOptions {
    Query {
        text,
        case: false,
        word: false,
        regex: false,
        include: " *.rs, ,src/** ",
        exclude: "",
    }
    .options()
}

fn found(path: &str, lines: &[(u64, usize)]) -> FileResult {
    FileResult {
        path: PathBuf::from(path),
        lines: lines
            .iter()
            .map(|&(line, matches)| LineResult {
                line,
                columns: (0..matches).map(|i| i * 4..i * 4 + 3).collect(),
                preview: Preview {
                    text: String::new(),
                    start: 0,
                    cut_before: false,
                    cut_after: false,
                },
            })
            .collect(),
    }
}

fn done(limit_reached: bool) -> Option<Outcome> {
    Some(Outcome::Done(Summary {
        limit_reached,
        ..Summary::default()
    }))
}

#[test]
fn the_status_says_how_much_could_not_be_read() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "needle");
    let unread = |unread| {
        Some(Outcome::Done(Summary {
            unread,
            ..Summary::default()
        }))
    };
    model.take(generation, Vec::new(), unread(1));
    let one = format!("{} · {}", t("Keine Treffer"), t("1 Eintrag war nicht lesbar"));
    assert_eq!(model.status(), (one, false));
    let generation = searching(&mut model, "needles");
    model.take(generation, Vec::new(), unread(2));
    assert!(model.status().0.contains('2'), "{:?}", model.status());
}

fn searching(model: &mut Model, text: &str) -> u64 {
    let pending = model.changed();
    let Started::Search { generation } = model.start(pending, &query(text)) else {
        panic!("no search started");
    };
    generation
}

#[test]
fn the_patterns_are_split_at_commas_and_trimmed() {
    let options = query("x");
    assert_eq!(options.include, ["*.rs", "src/**"]);
    assert!(options.exclude.is_empty());
    assert_eq!(options.max_results, LIMIT);
}

#[test]
fn each_toggle_and_file_pattern_sets_its_own_option_of_the_search() {
    for (case, word, regex) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let options = Query {
            text: "x",
            case,
            word,
            regex,
            include: "src",
            exclude: "lib.rs, docs",
        }
        .options();
        assert_eq!(
            (options.case_sensitive, options.whole_word, options.regex),
            (case, word, regex)
        );
        assert_eq!(options.include, ["src"]);
        assert_eq!(options.exclude, ["lib.rs", "docs"]);
    }
}

#[test]
fn a_pattern_that_is_no_regular_expression_clears_the_matches_and_says_so() {
    let root = crate::testing::scratch("search-panel-invalid");
    let options = Query {
        text: "fn (",
        case: false,
        word: false,
        regex: true,
        include: "",
        exclude: "",
    }
    .options();
    let mut model = Model::new(root.to_path_buf());
    let before = searching(&mut model, "a");
    model.take(before, vec![found("a.rs", &[(1, 1)])], done(false));
    let pending = model.changed();
    let Started::Search { generation } = model.start(pending, &options) else {
        panic!("no search started");
    };
    let result = crate::search(&root, &options, &Cancel::new(), |_| ());
    model.take(generation, vec![], Some(Outcome::from(result)));
    let (status, problem) = model.status();
    assert!(problem);
    assert!(status.starts_with(&tf("Ungültiges Suchmuster: {}", &[""])), "{status}");
    assert!(model.groups().is_empty());
    assert!(!model.can_replace_all());
}

#[test]
fn a_search_cut_at_its_limit_shows_that_many_matches_and_asks_to_narrow_it() {
    let root = crate::testing::scratch("search-panel-limit");
    crate::testing::write(&root, "many.txt", &"hit\n".repeat(LIMIT + 1000));
    let options = Query {
        text: "hit",
        case: false,
        word: false,
        regex: false,
        include: "",
        exclude: "",
    }
    .options();
    let mut model = Model::new(root.to_path_buf());
    let pending = model.changed();
    let Started::Search { generation } = model.start(pending, &options) else {
        panic!("no search started");
    };
    let mut files = Vec::new();
    let result = crate::search(&root, &options, &Cancel::new(), |file| files.push(file));
    model.take(generation, files, Some(Outcome::from(result)));
    let expected = tf("Mehr als {} Treffer — Suche eingrenzen", &[&LIMIT.to_string()]);
    assert_eq!(model.status(), (expected, false));
    assert_eq!(model.groups().first().map(|group| group.matches), Some(LIMIT));
}

#[test]
fn only_the_latest_change_starts_and_the_same_options_do_not_start_again() {
    let mut model = Model::new("/p".into());
    let old = model.changed();
    let new = model.changed();
    assert_eq!(model.start(old, &query("a")), Started::Nothing);
    assert_eq!(model.start(new, &query("a")), Started::Search { generation: 1 });
    let again = model.changed();
    assert_eq!(model.start(again, &query("a")), Started::Nothing);
    let empty = model.changed();
    assert_eq!(model.start(empty, &query("")), Started::Cleared);
    assert!(!model.searching());
}

#[test]
fn matches_are_grouped_in_path_order_and_an_older_search_is_dropped() {
    let mut model = Model::new("/p".into());
    let first = searching(&mut model, "a");
    let second = searching(&mut model, "b");
    assert_eq!(
        model.take(first, vec![found("/p/z.rs", &[(1, 1)])], None),
        Taken::Nothing
    );
    assert_eq!(
        model.take(
            second,
            vec![found("/p/b.rs", &[(1, 2)]), found("/p/a.rs", &[(3, 0)])],
            None
        ),
        Taken::Added(vec![0, 1])
    );
    let relative: Vec<&str> = model.groups().iter().map(|g| g.relative.as_str()).collect();
    assert_eq!(relative, ["a.rs", "b.rs"]);
    assert_eq!(model.status(), (tf("{} Treffer in {} Dateien", &["3", "2"]), false));
    assert!(!model.can_replace_all());
    assert_eq!(model.take(second, vec![], done(false)), Taken::Added(vec![]));
    assert!(model.can_replace_all());
    assert!(!model.running());
}

#[test]
fn batches_merge_in_path_order_and_name_the_positions_of_their_new_groups() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    let first = vec![found("/p/m.rs", &[(1, 1)]), found("/p/c.rs", &[(1, 2)])];
    assert_eq!(model.take(generation, first, None), Taken::Added(vec![0, 1]));
    let second = vec![
        found("/p/z.rs", &[(1, 1)]),
        found("/p/a.rs", &[(1, 1)]),
        found("/p/d.rs", &[(1, 1)]),
    ];
    assert_eq!(model.take(generation, second, None), Taken::Added(vec![0, 2, 4]));
    let relative: Vec<&str> = model.groups().iter().map(|g| g.relative.as_str()).collect();
    assert_eq!(relative, ["a.rs", "c.rs", "d.rs", "m.rs", "z.rs"]);
    assert_eq!(model.matches, 6);
    for group in model.groups() {
        assert_eq!(model.group(&group.path).map(|g| &g.path), Some(&group.path));
    }
    assert!(model.group(Path::new("/p/b.rs")).is_none());
    assert!(model.has(&Spot::File("/p/d.rs".into())));
    assert!(!model.has(&Spot::File("/p/e.rs".into())));
}

#[test]
fn files_outside_the_folder_and_names_alike_still_find_their_own_group() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    let files = vec![
        found("/p/x/a.rs", &[(1, 1)]),
        found("x/a.rs", &[(2, 1)]),
        found("/elsewhere/b.rs", &[(3, 1)]),
    ];
    model.take(generation, files, None);
    let paths: Vec<&Path> = model.groups().iter().map(|g| g.path.as_path()).collect();
    assert_eq!(
        paths,
        [
            Path::new("/elsewhere/b.rs"),
            Path::new("x/a.rs"),
            Path::new("/p/x/a.rs")
        ],
        "a later file of a batch goes before an earlier one with the same relative path"
    );
    assert_eq!(model.group(Path::new("/p/x/a.rs")).map(|g| g.lines[0].line), Some(1));
    assert_eq!(model.group(Path::new("x/a.rs")).map(|g| g.lines[0].line), Some(2));
    assert_eq!(
        model.group(Path::new("/elsewhere/b.rs")).map(|g| g.lines[0].line),
        Some(3)
    );
}

#[test]
fn only_new_groups_the_user_did_not_fold_open() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    model.folded("/p/b.rs".into(), true);
    let Taken::Added(added) = model.take(
        generation,
        vec![found("/p/b.rs", &[(1, 1)]), found("/p/a.rs", &[(1, 1)])],
        None,
    ) else {
        panic!("the groups were not added");
    };
    assert_eq!(model.unfolded_at(&added), [Spot::File("/p/a.rs".into())]);
    assert_eq!(model.unfolded_at(&[7]), []);
}

#[test]
fn rows_and_their_targets_follow_the_groups() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    model.take(generation, vec![found("/p/a.rs", &[(4, 2), (9, 1)])], done(false));
    let file = Spot::File("/p/a.rs".into());
    assert_eq!(model.children(None), 1);
    assert_eq!(model.child(0, None), Some(file.clone()));
    assert_eq!(model.children(Some(&file)), 2);
    assert_eq!(model.child(1, Some(&file)), Some(Spot::Line("/p/a.rs".into(), 1)));
    assert_eq!(model.child(2, Some(&file)), None);
    assert_eq!(model.target(&file), Some(("/p/a.rs".into(), 4, 0..3)));
    let line = Spot::Line("/p/a.rs".into(), 1);
    assert_eq!(
        model.replacement(&line),
        Some(("/p/a.rs".into(), Only::Line(9, std::iter::once(0..3).collect())))
    );
    assert_eq!(model.replacement(&file), Some(("/p/a.rs".into(), Only::All)));
    assert!(!model.has(&Spot::Line("/p/a.rs".into(), 2)));
    model.folded("/p/a.rs".into(), true);
    assert!(model.unfolded().is_empty());
}

#[test]
fn a_search_again_replaces_the_matches_only_when_it_ends() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    model.take(generation, vec![found("/p/a.rs", &[(1, 1)])], done(false));
    let refresh = model.refresh_soon().expect("matches show");
    assert_eq!(model.refresh(refresh, &query("b")), None);
    let again = model.refresh(refresh, &query("a")).expect("same options");
    model.spawned(Cancel::new(), false);
    assert_eq!(model.files(), [PathBuf::from("/p/a.rs")]);
    assert_eq!(
        model.take(again, vec![found("/p/b.rs", &[(2, 1)])], done(false)),
        Taken::Replaced
    );
    assert_eq!(model.files(), [PathBuf::from("/p/b.rs")]);
}

/// A search for "a" whose thread is at work, asked to search again twice meanwhile.
fn changed_while_running(model: &mut Model) -> (u64, Cancel) {
    let generation = searching(model, "a");
    let cancel = Cancel::new();
    model.spawned(cancel.clone(), true);
    for _ in 0..2 {
        let refresh = model.refresh_soon().expect("a search is on show");
        assert_eq!(model.refresh(refresh, &query("a")), None);
    }
    (generation, cancel)
}

#[test]
fn changes_during_a_search_let_it_end_and_are_followed_by_one_more() {
    let mut model = Model::new("/p".into());
    let (generation, cancel) = changed_while_running(&mut model);
    assert!(!cancel.is_cancelled());
    let batch = vec![found("/p/a.rs", &[(1, 1)])];
    assert_eq!(model.take(generation, batch, None), Taken::Added(vec![0]));
    assert_eq!(model.follow_up(), None, "it still runs");
    assert_eq!(model.take(generation, vec![], done(false)), Taken::Added(vec![]));
    let refresh = model.follow_up().expect("the files changed meanwhile");
    assert_eq!(model.follow_up(), None);
    let again = model.refresh(refresh, &query("a")).expect("nothing runs");
    model.spawned(Cancel::new(), false);
    assert_eq!(model.take(again, vec![], done(false)), Taken::Replaced);
    assert_eq!(model.follow_up(), None, "nothing changed since");
}

#[test]
fn a_search_stopped_suspended_or_replaced_is_not_followed_by_another() {
    let mut model = Model::new("/p".into());
    let (generation, _) = changed_while_running(&mut model);
    model.stop();
    model.take(generation, vec![], done(false));
    assert_eq!(model.follow_up(), None);

    let mut model = Model::new("/p".into());
    changed_while_running(&mut model);
    assert!(model.suspend().is_some(), "coming into view searches again");
    assert_eq!(model.follow_up(), None);

    let mut model = Model::new("/p".into());
    let (old, _) = changed_while_running(&mut model);
    let new = searching(&mut model, "b");
    model.spawned(Cancel::new(), true);
    assert_eq!(model.take(old, vec![], done(false)), Taken::Nothing);
    model.take(new, vec![], done(false));
    assert_eq!(model.follow_up(), None);
}

#[test]
fn suspending_a_search_cancels_it_and_drops_batches_still_in_flight() {
    let mut model = Model::new("/p".into());
    let before = searching(&mut model, "a");
    let cancel = Cancel::new();
    model.spawned(cancel.clone(), true);
    let refresh = model.suspend().unwrap();
    assert!(cancel.is_cancelled());
    assert_eq!(
        model.take(before, vec![found("/p/old.rs", &[(1, 1)])], done(false)),
        Taken::Nothing
    );
    let again = model.refresh(refresh, &query("a")).unwrap();
    model.spawned(Cancel::new(), false);
    assert_eq!(
        model.take(again, vec![found("/p/new.rs", &[(1, 1)])], done(false)),
        Taken::Replaced
    );
    assert_eq!(model.files(), [PathBuf::from("/p/new.rs")]);
}

#[test]
fn a_search_suspended_before_its_end_goes_on_for_the_same_options() {
    let mut model = Model::new("/p".into());
    assert_eq!(model.suspend(), None, "nothing runs");
    let generation = searching(&mut model, "a");
    model.spawned(Cancel::new(), true);
    model.take(generation, vec![found("/p/a.rs", &[(1, 1)])], None);
    let refresh = model.suspend().expect("the search ran");
    assert!(model.searching() && !model.running() && !model.can_replace_all());
    assert_eq!(model.suspend(), None, "it is suspended already");
    let same = model.changed();
    assert_eq!(model.start(same, &query("a")), Started::Nothing);
    assert!(model.refresh(refresh, &query("a")).is_some());
    assert!(model.running());
}

#[test]
fn a_search_that_could_not_start_leaves_nothing_running_and_can_be_repeated() {
    let mut model = Model::new("/p".into());
    searching(&mut model, "a");
    model.spawned(Cancel::new(), true);
    model.spawn_failed();
    assert!(model.searching() && !model.running());
    assert_eq!(model.status(), (t("Suche läuft …").to_string(), false));
    let refresh = model.refresh_soon().expect("the search is still on show");
    assert!(model.refresh(refresh, &query("a")).is_some());
}

#[test]
fn a_search_again_that_does_not_end_leaves_the_outcome_before_it() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    model.take(generation, vec![found("/p/a.rs", &[(1, 1)])], done(false));
    for halt in [
        |model: &mut Model| assert!(model.suspend().is_some()),
        Model::spawn_failed,
    ] {
        let refresh = model.next_refresh();
        assert!(model.refresh(refresh, &query("a")).is_some());
        model.spawned(Cancel::new(), false);
        assert!(!model.can_replace_all(), "the matches may be old");
        assert_eq!(model.status(), (t("1 Treffer in 1 Datei").to_string(), false));
        halt(&mut model);
        assert!(model.can_replace_all());
    }
}

#[test]
fn a_search_told_to_stop_runs_until_its_end_comes() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    let cancel = Cancel::new();
    model.spawned(cancel.clone(), true);
    model.stop();
    assert!(cancel.is_cancelled() && model.running());
    model.take(generation, vec![], done(false));
    assert!(!model.running());
    let pending = model.changed();
    assert_eq!(model.start(pending, &query("")), Started::Cleared);
    assert_eq!(model.refresh_soon(), None);
}

#[test]
fn the_status_says_why_nothing_shows() {
    let mut model = Model::new("/p".into());
    let generation = searching(&mut model, "a");
    assert_eq!(model.status(), (t("Suche läuft …").to_string(), false));
    model.take(generation, vec![], done(false));
    assert_eq!(model.status(), (t("Keine Treffer").to_string(), false));
    let generation = searching(&mut model, "(");
    model.take(
        generation,
        vec![],
        Some(Outcome::Failed(SearchError::Pattern("x".into()))),
    );
    assert!(model.status().1);
    let generation = searching(&mut model, "b");
    model.take(generation, vec![found("/p/a.rs", &[(1, 1)])], done(true));
    assert!(!model.can_replace_all());
}

#[test]
fn the_menu_offers_replacing_only_with_the_replace_field() {
    let line = Spot::Line("/p/a.rs".into(), 0);
    assert_eq!(Model::menu(&line, false).len(), 1);
    assert_eq!(Model::menu(&line, true)[1], (t("Ersetzen"), MenuCommand::Replace));
    assert_eq!(replaced_note(0, 0), None);
    assert_eq!(replaced_note(1, 1), Some(t("1 Treffer ersetzt").to_string()));
}

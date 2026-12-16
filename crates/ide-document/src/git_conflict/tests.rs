use super::*;

const TWO: &str = "start\n<<<<<<< HEAD\nours one\n=======\ntheirs one\n>>>>>>> topic\nmiddle\n<<<<<<< HEAD\nours two\n=======\ntheirs two\n>>>>>>> topic\nend\n";

fn stages() -> Stages {
    Stages {
        base: Some("start\nbase one\nmiddle\nbase two\nend\n".into()),
        ours: Some("start\nours one\nmiddle\nours two\nend\n".into()),
        theirs: Some("start\ntheirs one\nmiddle\ntheirs two\nend\n".into()),
    }
}

/// What the view does with a change the model made: nothing, as the model already holds it; an undo comes back as
/// the edit that restores the text.
fn undo(document: &mut Document, change: &Change, before: &str) {
    let removed = &before[change.bytes.clone()];
    document
        .apply(Edit {
            range_utf16: change.new_utf16(),
            text: removed.to_string(),
        })
        .unwrap();
}

#[test]
fn places_between_markers_are_found_with_their_base_from_the_versions_git_keeps() {
    let document = Document::untitled(TWO);
    let conflict = GitConflict::new(stages(), &document);
    let places = conflict.places();
    assert_eq!(places.len(), 2);
    assert_eq!(
        (places[0].ours.as_str(), places[0].theirs.as_str()),
        ("ours one\n", "theirs one\n")
    );
    assert_eq!(places[0].base.as_deref(), Some("base one\n"));
    assert_eq!(places[1].base.as_deref(), Some("base two\n"));
    assert_eq!(
        &TWO[places[1].bytes.clone()],
        "<<<<<<< HEAD\nours two\n=======\ntheirs two\n>>>>>>> topic\n"
    );
    assert_eq!(conflict.open().collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn a_place_written_with_its_base_lines_takes_them_and_without_a_base_version_has_none() {
    let text = "<<<<<<< ours\na\n||||||| base\nb\n=======\nc\n>>>>>>> theirs\n<<<<<<< HEAD\nx\n=======\ny\n";
    let without = Stages { base: None, ..stages() };
    let conflict = GitConflict::new(without, &Document::untitled(text));
    assert_eq!(conflict.places().len(), 1, "the second has no closing marker");
    let place = &conflict.places()[0];
    assert_eq!(
        (place.ours.as_str(), place.base.as_deref(), place.theirs.as_str()),
        ("a\n", Some("b\n"), "c\n")
    );
    let both_added = GitConflict::new(Stages::default(), &Document::untitled(TWO));
    assert!(both_added.places().iter().all(|place| place.base.is_none()));
}

#[test]
fn each_choice_replaces_its_place_and_decides_it() {
    let mut document = Document::untitled(TWO);
    let mut conflict = GitConflict::new(stages(), &document);
    conflict.choose(&mut document, 1, Choice::Both).unwrap();
    assert_eq!(conflict.places()[1].state, PlaceState::Decided(Some(Choice::Both)));
    assert_eq!(conflict.open().collect::<Vec<_>>(), [0]);
    conflict.choose(&mut document, 0, Choice::Theirs).unwrap();
    assert_eq!(
        document.text().to_string(),
        "start\ntheirs one\nmiddle\nours two\ntheirs two\nend\n"
    );
    assert!(conflict.is_settled());
    assert!(merge::conflict_markers(&document.text().to_string()).is_empty());
    assert_eq!(
        conflict.choose(&mut document, 0, Choice::Ours),
        Err(ChooseError::NoPlace)
    );
}

#[test]
fn undoing_a_choice_opens_its_place_again() {
    let mut document = Document::untitled(TWO);
    let mut conflict = GitConflict::new(stages(), &document);
    let change = conflict.choose(&mut document, 0, Choice::Ours).unwrap();
    assert_eq!(conflict.open().collect::<Vec<_>>(), [1]);
    undo(&mut document, &change, TWO);
    assert_eq!(document.text().to_string(), TWO);
    assert!(conflict.follow(&document));
    assert_eq!(conflict.open().collect::<Vec<_>>(), [0, 1]);
    assert_eq!(conflict.places()[0].base.as_deref(), Some("base one\n"));
}

#[test]
fn a_choice_against_an_older_revision_is_refused() {
    let mut document = Document::untitled(TWO);
    let mut conflict = GitConflict::new(stages(), &document);
    document
        .apply(Edit {
            range_utf16: 0..0,
            text: "new first line\n".into(),
        })
        .unwrap();
    assert_eq!(conflict.choose(&mut document, 0, Choice::Ours), Err(ChooseError::Stale));
    conflict.follow(&document);
    conflict.choose(&mut document, 0, Choice::Ours).unwrap();
    assert!(
        document
            .text()
            .to_string()
            .starts_with("new first line\nstart\nours one\nmiddle\n")
    );
}

#[test]
fn markers_removed_by_hand_decide_a_place_without_a_choice() {
    let mut document = Document::untitled(TWO);
    let mut conflict = GitConflict::new(stages(), &document);
    let range = conflict.places()[0].utf16.clone();
    document
        .apply(Edit {
            range_utf16: range,
            text: "by hand\n".into(),
        })
        .unwrap();
    conflict.follow(&document);
    assert_eq!(conflict.places()[0].state, PlaceState::Decided(None));
    assert_eq!(conflict.place_near(0), Some(1));
}

#[test]
fn only_markers_of_seven_signs_count() {
    assert!(marker("<<<<<<< HEAD\n", '<') && marker(">>>>>>>\r\n", '>') && marker("|||||||", '|'));
    assert!(!marker("<<<<<<<< long\n", '<') && !marker("<<<<<<<x\n", '<'));
}

#[test]
fn deciding_one_of_two_alike_places_keeps_its_choice_and_the_other_open() {
    let place = "<<<<<<< HEAD\nsame\n=======\nother\n>>>>>>> topic\n";
    let text = format!("a\n{place}b\n{place}c\n");
    let mut document = Document::untitled(&text);
    let mut conflict = GitConflict::new(Stages::default(), &document);
    assert_eq!(conflict.open().count(), 2);
    let change = conflict.choose(&mut document, 0, Choice::Ours).unwrap();
    conflict.follow(&document);
    let states: Vec<PlaceState> = conflict.places().iter().map(|place| place.state).collect();
    assert_eq!(states, [PlaceState::Decided(Some(Choice::Ours)), PlaceState::Open]);
    undo(&mut document, &change, &text);
    conflict.follow(&document);
    assert_eq!(conflict.open().count(), 2, "the undo opens the decided place again");
    assert_eq!(conflict.places().len(), 2);
}

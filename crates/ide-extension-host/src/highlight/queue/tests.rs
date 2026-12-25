use super::*;
use crate::highlight::Update;
use ide_document::Point;

fn grammar(number: u64) -> Arc<Grammar> {
    let dir = ide_core::testing::scratch("queue");
    let manifest = "id = \"birch\"\nname = \"Birch\"\nversion = \"1.0.0\"\nschema_version = 1\n";
    std::fs::write(dir.join("extension.toml"), manifest).unwrap();
    Arc::new(Grammar {
        number,
        name: "birch".into(),
        query: String::new(),
        embeds: String::new(),
        file: dir.join("birch.wasm"),
        _package: ide_extensions::Package::read(&dir, None).unwrap(),
    })
}

fn document(grammar: &Arc<Grammar>, text: &str, visible: Range<usize>) -> Document {
    let heard: Listener = Arc::new(|_: Update| {});
    Document::new(grammar.clone(), Text::new(text), Revision::new(1), visible, heard)
}

/// `piece` put in at `at`, which makes the text `text`.
fn insert(document: &mut Document, at: usize, piece: &str, text: &str) {
    let nowhere = Point {
        line: 0,
        utf8: 0,
        utf16: 0,
        utf32: 0,
    };
    let change = Change {
        revision: Revision::new(document.revision + 1),
        bytes: at..at,
        utf16: at..at,
        start: nowhere,
        old_end: nowhere,
        new_end: nowhere,
        text_utf16: piece.len(),
        text: piece.into(),
    };
    document.edited(&change, &Text::new(text));
}

fn colour(queue: &mut Queue, now: Instant) -> Work {
    match queue.next(now) {
        Ok(Job::Colour(work)) => work,
        _ => panic!("nothing to colour"),
    }
}

fn succeed(queue: &mut Queue, work: &Work) {
    let document = queue.documents.get_mut(&work.document).unwrap();
    document.succeeds(Some(Sent {
        run: 1,
        revision: work.revision,
    }));
    if document.revision == work.revision {
        document.coloured(&work.range);
    }
}

#[test]
fn the_visible_part_comes_first_and_the_rest_once_nobody_types() {
    let mut queue = Queue::default();
    let long = "x".repeat(PIECE + 100);
    let number = queue.open(document(&grammar(1), &long, 200..300));
    let now = Instant::now();
    let first = colour(&mut queue, now);
    assert_eq!((first.range.clone(), first.sent), (200..300, None));
    succeed(&mut queue, &first);
    let rest = colour(&mut queue, now);
    assert_eq!(rest.range, 0..PIECE);
    succeed(&mut queue, &rest);
    let last = colour(&mut queue, now);
    assert_eq!(last.range, PIECE..long.len());
    succeed(&mut queue, &last);
    assert!(matches!(queue.next(now), Err(None)), "all is coloured");

    insert(queue.documents.get_mut(&number).unwrap(), 0, "y", &format!("y{long}"));
    let edited = colour(&mut queue, now);
    assert_eq!((edited.range.clone(), edited.edits.len()), (200..300, 1));
    assert_eq!(edited.sent.map(|sent| sent.revision), Some(1));
    succeed(&mut queue, &edited);
    assert!(matches!(queue.next(now), Err(Some(_))), "the rest waits");
    assert_eq!(colour(&mut queue, now + QUIET * 4).range, 0..PIECE);
}

#[test]
fn an_edit_during_a_job_makes_its_answer_stale_and_is_sent_next() {
    let mut queue = Queue::default();
    let number = queue.open(document(&grammar(1), "abc", 0..3));
    let now = Instant::now();
    let work = colour(&mut queue, now);
    insert(queue.documents.get_mut(&number).unwrap(), 0, "d", "dabc");
    succeed(&mut queue, &work);
    let next = colour(&mut queue, now);
    assert_eq!(
        (next.revision, next.range.clone()),
        (2, 0..3),
        "nothing of the old answer counts"
    );
    assert_eq!(next.edits.len(), 1);
    assert_eq!(next.sent.map(|sent| sent.revision), Some(1));
    let document = queue.documents.get_mut(&number).unwrap();
    assert!(document.fails(&Error::Service(crate::ServiceError::Crashed), true));
    assert_eq!(
        colour(&mut queue, now).sent,
        None,
        "after a crash the whole text is sent"
    );
}

#[test]
fn many_edits_become_the_whole_text_and_failures_end_the_tries() {
    let mut one = document(&grammar(1), "abc", 0..3);
    one.edits = Some(Vec::new());
    for _ in 0..=EDITS {
        insert(&mut one, 0, "", "abc");
    }
    assert!(one.edits.is_none());
    let slow = Error::Extension(Failure::TooSlow);
    for _ in 0..GIVES_UP {
        assert!(!one.fails(&slow, false));
    }
    insert(&mut one, 0, "", "abc");
    assert!(one.failed, "given up");
}

#[test]
fn ranges_keep_to_whole_characters_and_a_closed_document_is_let_go() {
    let mut queue = Queue::default();
    let grammar = grammar(1);
    let number = queue.open(document(&grammar, "aäb", 0..2));
    let other = queue.open(document(&grammar, "b", 0..0));
    assert_eq!(queue.documents.get(&number).unwrap().unseen(), Some(0..1));
    assert!(is_boundary(&Text::new("aäb"), 3) && !is_boundary(&Text::new("aäb"), 2));
    queue.close(number);
    assert!(matches!(queue.next(Instant::now()), Ok(Job::Close { last: false, .. })));
    queue.close(other);
    assert!(matches!(queue.next(Instant::now()), Ok(Job::Close { last: true, .. })));
}

#[test]
fn a_service_that_did_not_start_is_tried_again_without_an_edit() {
    let error = Error::Service(crate::error::ServiceError::Start(std::io::Error::other("no")));
    let pause = crate::highlight::pause_after(&error);
    assert_eq!(pause, Some(Duration::ZERO));
    assert!(document(&grammar(1), "a", 0..1).fails(&error, pause.is_some()));
}

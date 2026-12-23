use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use ide_lsp::lsp_types::{Position, Range as LspRange};

use super::*;
use crate::held::formatting::Formatting;

/// The text as formatting built it before it stopped copying whole texts (E323), from a whole copy of `text` and a
/// second one it was edited in, as the reference.
fn formatted_by_copies(text: &Text, edits: Vec<(Range<usize>, String)>) -> Option<String> {
    let old = text.to_string();
    let mut out = old.clone();
    for (range, new) in ide_document::back_to_front(edits) {
        let start = text.utf16_to_byte(range.start).ok()?;
        let end = text.utf16_to_byte(range.end).ok()?;
        out.replace_range(start..end, &new);
    }
    let ending = ["\r\n", "\n"].into_iter().find(|ending| old.ends_with(ending));
    if let Some(ending) = ending
        && !out.is_empty()
        && !out.ends_with('\n')
    {
        out.push_str(ending);
    }
    Some(out)
}

/// A small generator of the same numbers on every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % below.max(1) as u64).unwrap_or(0)
    }
}

const PIECES: [&str; 8] = ["a", "  ", "ä", "😀", "\n", "\r\n", "{x}", "é"];

fn text_of(numbers: &mut Numbers, pieces: usize) -> String {
    (0..pieces).map(|_| PIECES[numbers.next(PIECES.len())]).collect()
}

/// Edits of `text` between its character boundaries that do not overlap, from its start, some inserts at one place.
fn edits_of(numbers: &mut Numbers, text: &str) -> Vec<(Range<usize>, String)> {
    let mut places: Vec<usize> = vec![0];
    let mut utf16 = 0;
    for c in text.chars() {
        utf16 += c.len_utf16();
        places.push(utf16);
    }
    let mut cuts: Vec<usize> = (0..numbers.next(8))
        .map(|_| places[numbers.next(places.len())])
        .collect();
    cuts.sort_unstable();
    let mut edits = Vec::new();
    for pair in cuts.chunks(2) {
        let (start, end) = (pair[0], pair.get(1).copied().unwrap_or(pair[0]));
        let pieces = numbers.next(4);
        edits.push((start..end, text_of(numbers, pieces)));
        if start == end && numbers.next(2) == 0 {
            edits.push((start..start, text_of(numbers, 1)));
        }
    }
    edits
}

#[test]
fn the_text_built_in_one_pass_is_the_one_the_copies_made() {
    let mut numbers = Numbers(0x00da_6e0d);
    for _ in 0..2_000 {
        let pieces = numbers.next(60);
        let old = text_of(&mut numbers, pieces);
        let edits = edits_of(&mut numbers, &old);
        let text = Text::new(&old);
        assert_eq!(
            formatted(&text, edits.clone()),
            formatted_by_copies(&text, edits.clone()),
            "{old:?} with {edits:?}"
        );
    }
}

#[test]
fn edits_in_utf16_make_the_new_text() {
    let text = Text::new("a😀b\nc\n");
    let edits = vec![(0..1, "x".into()), (3..4, "yy".into()), (5..5, "z".into())];
    assert_eq!(formatted(&text, edits).as_deref(), Some("x😀yy\nzc\n"));
    assert_eq!(formatted(&text, vec![(0..99, String::new())]), None);
}

#[test]
fn formatting_keeps_the_line_break_that_ends_the_text() {
    let whole = |text: &str, new: &str| {
        let text = Text::new(text);
        let all = 0..text.len_utf16();
        formatted(&text, vec![(all, new.to_string())])
    };
    assert_eq!(whole("<p>\n</p>\n", "<p></p>").as_deref(), Some("<p></p>\n"));
    assert_eq!(whole("<p>\r\n</p>\r\n", "<p></p>").as_deref(), Some("<p></p>\r\n"));
    assert_eq!(whole("<p>\n</p>", "<p></p>").as_deref(), Some("<p></p>"));
    assert_eq!(whole("\n", "").as_deref(), Some(""));
}

/// What waits for a job, and a mark of whether it still lives.
fn waiting() -> (Waiting, Rc<()>) {
    let alive = Rc::new(());
    let held = alive.clone();
    (Box::new(move |_| drop(held)), alive)
}

#[test]
fn a_later_job_takes_the_place_of_the_earlier_one_and_what_waited_for_it() {
    let formatting = Formatting::default();
    let (one, two) = (EditorSerial::new(1), EditorSerial::new(2));
    let (save, saved) = waiting();
    assert!(formatting.start(one, 10, Revision::new(1), Some(save)));
    assert!(!formatting.start(two, 20, Revision::new(5), None));
    assert!(
        formatting.start(one, 11, Revision::new(2), None),
        "the save waits for the new job"
    );
    assert!(
        formatting.finish(one, 10).is_none(),
        "the earlier answer comes too late"
    );
    assert_eq!(Rc::strong_count(&saved), 2, "the save still waits");
    let ended = formatting.finish(one, 11).expect("the latest job ends");
    assert_eq!(ended.revision, Revision::new(2));
    assert!(ended.then.is_some());
    assert!(formatting.finish(one, 11).is_none(), "it ends once");
    assert_eq!(formatting.finish(two, 20).map(|e| e.revision), Some(Revision::new(5)));
}

#[test]
fn two_waiting_saves_both_wait_for_the_job_that_replaced_the_first() {
    let formatting = Formatting::default();
    let serial = EditorSerial::new(3);
    let (first, first_alive) = waiting();
    let (second, second_alive) = waiting();
    formatting.start(serial, 1, Revision::FIRST, Some(first));
    formatting.start(serial, 2, Revision::FIRST, Some(second));
    assert_eq!(
        (Rc::strong_count(&first_alive), Rc::strong_count(&second_alive)),
        (2, 2)
    );
    assert!(formatting.finish(serial, 2).and_then(|ended| ended.then).is_some());
}

#[test]
fn a_late_answer_after_the_editor_closed_finds_no_job_and_what_waited_is_freed() {
    let formatting = Formatting::default();
    let serial = EditorSerial::new(4);
    let (save, saved) = waiting();
    formatting.start(serial, 7, Revision::FIRST, Some(save));
    formatting.forget(serial);
    assert_eq!(Rc::strong_count(&saved), 1, "closing frees what waited");
    assert!(formatting.finish(serial, 7).is_none());
}

#[test]
fn typing_while_the_diff_runs_keeps_the_typed_text_and_drops_the_formatting() {
    let mut document = Document::untitled("a=1\nb=2\n");
    let (sent, plans) = channel();
    let owed = Owed::to(document.revision(), move |prepared| sent.send(prepared).unwrap_or(()));
    let snapshot = document.text().clone();
    let (start, typed) = channel::<()>();
    let worker = std::thread::spawn(move || {
        typed.recv().unwrap_or(());
        owed.plan(snapshot, "a = 1\nb = 2\n".into());
    });
    document
        .apply(ide_document::Edit {
            range_utf16: 8..8,
            text: "c".into(),
        })
        .unwrap_or_else(|error| panic!("{error}"));
    start.send(()).unwrap_or(());
    worker.join().unwrap_or(());
    let prepared = received(&plans);
    let revision = document.revision();
    assert_eq!(conclude(&mut document, prepared), Concluded::Stale);
    assert_eq!(document.text().to_string(), "a=1\nb=2\nc");
    assert_eq!(document.revision(), revision);
    assert!(plans.try_recv().is_err(), "answered once");
}

#[test]
fn the_planned_edits_make_the_formatter_s_text_on_the_revision_they_were_planned_for() {
    let old = "body{color:red}\n.c{padding:3px}\n";
    let new = "body {\n  color: red;\n}\n\n.c {\n  padding: 3px;\n}\n";
    let mut reference = Document::untitled(old);
    let expected = reference.reformat(new).unwrap_or_default();
    let mut document = Document::untitled(old);
    let (sent, plans) = channel();
    Owed::to(document.revision(), move |prepared| sent.send(prepared).unwrap_or(()))
        .plan(document.text().clone(), new.into());
    assert_eq!(conclude(&mut document, received(&plans)), Concluded::Changed(expected));
    assert_eq!(document.text().to_string(), new);
}

#[test]
fn a_server_s_edits_are_planned_on_the_work_lane_on_the_snapshot() {
    let old = "<p>\n</p>\n";
    let mut document = Document::untitled(old);
    let (sent, plans) = channel();
    let owed = Owed::to(document.revision(), move |prepared| sent.send(prepared).unwrap_or(()));
    let edit = TextEdit::new(
        LspRange::new(Position::new(0, 0), Position::new(2, 0)),
        "<p></p>".into(),
    );
    owed.plan_server_edits(document.text().clone(), Ok(vec![edit]));
    let prepared = received(&plans);
    assert_eq!(conclude(&mut document, prepared), {
        let mut reference = Document::untitled(old);
        Concluded::Changed(reference.reformat("<p></p>\n").unwrap_or_default())
    });
    assert_eq!(document.text().to_string(), "<p></p>\n");
}

#[test]
fn an_empty_or_failed_answer_ends_the_job_without_a_change() {
    for answer in [Ok(vec![]), Err(ide_lsp::Error::Unsupported("textDocument/formatting"))] {
        let mut document = Document::untitled("x\n");
        let (sent, plans) = channel();
        Owed::to(document.revision(), move |prepared| sent.send(prepared).unwrap_or(()))
            .plan_server_edits(document.text().clone(), answer);
        let concluded = conclude(&mut document, received(&plans));
        assert!(
            matches!(concluded, Concluded::Kept | Concluded::Failed(_)),
            "{concluded:?}"
        );
        assert_eq!(document.text().to_string(), "x\n");
    }
}

#[test]
fn a_worker_that_fails_still_answers_once() {
    let (sent, answers) = channel();
    let owed = Owed::to(Revision::FIRST, move |prepared| sent.send(prepared).unwrap_or(()));
    let worker = std::thread::spawn(move || {
        let _owed = owed;
        panic!("the worker fails");
    });
    assert!(worker.join().is_err());
    assert!(matches!(received(&answers), Prepared::Failed(_)));
    assert!(answers.try_recv().is_err(), "once");
}

fn received(answers: &Receiver<Prepared>) -> Prepared {
    answers
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("no answer came"))
}

use ide_document::{Document, Edit};
use ide_theme::Code;

use super::*;

const VISIBLE: Range<usize> = 0..20;

fn open(grammar: Grammar, text: &str) -> (Document, Syntax) {
    let document = Document::untitled(text);
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(grammar));
    syntax.set_coloured(true);
    settle(&mut syntax, &document);
    (document, syntax)
}

fn settle(syntax: &mut Syntax, document: &Document) {
    let (text, revision) = (document.text(), document.revision());
    let mut early = None;
    let answer = syntax
        .job(text, revision)
        .expect("a parse")
        .showing(VISIBLE)
        .run_painting(|painted| early = Some(painted));
    syntax.take_painted(early.expect("colours"), text, revision);
    assert!(syntax.take(answer, revision));
    while let Some(job) = syntax.paint(text, revision, &VISIBLE) {
        syntax.take_painted(job.run(), text, revision);
    }
}

fn change(document: &mut Document, syntax: &mut Syntax, needle: &str, length: usize, text: &str) {
    let at = document.text().to_string().find(needle).expect("the place of an edit");
    let change = document
        .apply(Edit {
            range_utf16: at..at + length,
            text: text.into(),
        })
        .expect("an edit");
    syntax.edited(&change);
}

/// The colours of every line, as after a parse from scratch.
fn all(document: &Document, syntax: &Syntax) -> Vec<Option<Vec<Span>>> {
    (0..document.text().line_count())
        .map(|line| syntax.line_colours(line).map(<[Span]>::to_vec))
        .collect()
}

#[test]
fn colours_after_edits_equal_those_of_a_fresh_parse() {
    let body = "let a = f(1);\n".repeat(700);
    let text = format!("<b>x</b>\n<script>\n{body}</script>\n<style>\n.a {{ color: red }}\n</style>\n");
    let (mut document, mut syntax) = open(Grammar::Html, &text);
    for (needle, length, new) in [
        ("f(1)", 0, "g(2) + "),
        ("color", 5, "margin"),
        ("let a", 0, "/* "),
        ("</script>", 0, "*/\n"),
        ("<b>", 3, "<i>\n"),
    ] {
        change(&mut document, &mut syntax, needle, length, new);
        settle(&mut syntax, &document);
        let (_, fresh) = open(Grammar::Html, &document.text().to_string());
        assert_eq!(all(&document, &syntax), all(&document, &fresh), "after {needle}");
    }
}

#[test]
fn an_answer_the_document_moved_past_changes_no_colours_but_the_edited_ones_stay_in_place() {
    let (mut document, mut syntax) = open(Grammar::Rust, "fn a() {}\nfn b() {}\n");
    change(&mut document, &mut syntax, "fn b", 0, "\n");
    let asked = document.revision();
    let mut early = None;
    let answer = syntax
        .job(document.text(), asked)
        .expect("a parse")
        .run_painting(|painted| early = Some(painted));
    change(&mut document, &mut syntax, "fn a", 0, "\n");
    let before = all(&document, &syntax);
    let changed = syntax.take_painted(early.expect("colours"), document.text(), document.revision());
    assert!(changed.is_empty());
    assert!(!syntax.take(answer, document.revision()));
    assert_eq!(all(&document, &syntax), before);
    let moved = syntax.line_colours(3).expect("colours moved along");
    assert_eq!((moved[0].start, moved[0].end, moved[0].code), (0, 2, Code::Keyword));
    settle(&mut syntax, &document);
    let (_, fresh) = open(Grammar::Rust, &document.text().to_string());
    assert_eq!(all(&document, &syntax), all(&document, &fresh));
}

#[test]
fn an_answer_to_another_grammar_is_dropped() {
    let document = Document::untitled("let a = 1\n");
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(Grammar::Swift));
    syntax.set_coloured(true);
    let job = syntax.job(document.text(), document.revision()).expect("a parse");
    syntax.set_grammar(Some(Grammar::JavaScript));
    let mut early = None;
    let _ = job.run_painting(|painted| early = Some(painted));
    let changed = syntax.take_painted(early.expect("colours"), document.text(), document.revision());
    assert!(changed.is_empty() && syntax.line_colours(0).is_none());
}

#[test]
fn one_worker_colours_at_a_time_and_a_refused_one_is_asked_again() {
    let text = "let a = 1;\n".repeat(3_000);
    let document = Document::untitled(&text);
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(Grammar::JavaScript));
    syntax.set_coloured(true);
    let answer = syntax
        .job(document.text(), document.revision())
        .expect("a parse")
        .showing(VISIBLE)
        .run();
    assert!(syntax.take(answer, document.revision()));
    let (text, revision) = (document.text(), document.revision());
    let job = syntax.paint(text, revision, &VISIBLE).expect("lines to colour");
    assert_eq!(job.lines, VISIBLE);
    assert!(syntax.paint(text, revision, &VISIBLE).is_none());
    syntax.paint_refused();
    assert!(syntax.paint(text, revision, &VISIBLE).is_some());
}

#[test]
fn a_document_without_colours_keeps_none() {
    let (document, mut syntax) = open(Grammar::Rust, "fn a() {}\n");
    assert!(syntax.line_colours(0).is_some());
    syntax.set_coloured(false);
    assert!(syntax.line_colours(0).is_none());
    assert!(syntax.paint(document.text(), document.revision(), &VISIBLE).is_none());
}

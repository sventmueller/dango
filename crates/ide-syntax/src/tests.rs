use std::path::Path;

use ide_document::syntax::Language;
use ide_document::{Document, Edit, Text};

use crate::{Grammar, Kind, Syntax};

mod languages;

/// A document of `text` in `grammar` with its parse settled.
fn parsed(grammar: Grammar, text: &str) -> (Document, Syntax) {
    let document = Document::untitled(text);
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(grammar));
    settle(&mut syntax, &document);
    (document, syntax)
}

fn settle(syntax: &mut Syntax, document: &Document) {
    let job = syntax
        .job(document.text(), document.revision())
        .expect("a parse to run");
    assert!(syntax.take(job.run(), document.revision()));
}

fn folds(syntax: &Syntax) -> Vec<(usize, usize)> {
    let structure = syntax.structure().expect("a structure");
    structure.folds.iter().map(|fold| (fold.start, fold.end)).collect()
}

const RUST: &str = "use std::io;
use std::fs;

/// Docs
/// more
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    fn new() -> Point {
        Point {
            x: 0,
            y: 0,
        }
    }
}

/* a
   b */
fn main() {}
";

#[test]
fn rust_folds_imports_comments_and_bodies_and_keeps_closing_braces_visible() {
    let (_, syntax) = parsed(Grammar::Rust, RUST);
    assert_eq!(
        folds(&syntax),
        [(0, 1), (3, 4), (5, 7), (10, 16), (11, 15), (12, 14), (19, 20)]
    );
}

#[test]
fn go_folds_an_import_list_a_struct_a_function_and_a_switch() {
    let text = "package main

import (
\t\"fmt\"
\t\"os\"
)

type T struct {
\tA int
}

func main() {
\tswitch os.Args[0] {
\tcase \"a\":
\t\tfmt.Println(\"a\")
\t}
}
";
    let (_, syntax) = parsed(Grammar::Go, text);
    assert_eq!(folds(&syntax), [(2, 4), (7, 8), (11, 15), (12, 14)]);
}

#[test]
fn the_selection_grows_by_nodes_in_typescript_and_shrinks_back() {
    let (document, mut syntax) = parsed(Grammar::TypeScript, "const x = foo(a, [bee, c]);\n");
    let text = document.text();
    let mut selection = 19..19;
    let mut grown = vec![];
    for _ in 0..6 {
        selection = syntax.grow(text, selection).expect("a larger node");
        grown.push(selection.clone());
    }
    assert_eq!(grown, [18..21, 17..25, 13..26, 10..26, 6..26, 0..27]);
    for expected in [6..26, 10..26, 13..26, 17..25, 18..21, 19..19] {
        selection = syntax.shrink(&selection).expect("a step back");
        assert_eq!(selection, expected);
    }
    assert_eq!(
        syntax.shrink(&selection),
        None,
        "the first selection has nothing before it"
    );
}

#[test]
fn moving_the_selection_starts_a_new_history() {
    let (document, mut syntax) = parsed(Grammar::TypeScript, "const x = foo(a, [bee, c]);\n");
    let grown = syntax.grow(document.text(), 19..19).expect("a node");
    assert_eq!(grown, 18..21);
    assert_eq!(syntax.shrink(&(0..1)), None);
    assert_eq!(syntax.shrink(&grown), None, "the history went with the other selection");
}

#[test]
fn the_outline_of_python_has_constants_functions_classes_and_methods() {
    let text = "MAX_SIZE = 10
lower = 1

def top():
    pass

class Box:
    def open(self):
        pass

    @staticmethod
    def make():
        pass
";
    let (_, syntax) = parsed(Grammar::Python, text);
    let structure = syntax.structure().expect("a structure");
    let outline: Vec<_> = structure
        .outline
        .iter()
        .map(|symbol| (symbol.name.as_str(), symbol.kind, symbol.depth, symbol.head_line))
        .collect();
    assert_eq!(
        outline,
        [
            ("MAX_SIZE", Kind::Const, 0, 0),
            ("top", Kind::Function, 0, 3),
            ("Box", Kind::Class, 0, 6),
            ("open", Kind::Method, 1, 7),
            ("make", Kind::Method, 1, 11),
        ]
    );
    let class = &structure.outline[2];
    assert_eq!(
        (class.head.clone(), class.end_line),
        (text.find("Box").unwrap()..text.find("Box").unwrap() + 3, 12)
    );
}

#[test]
fn an_incremental_parse_equals_a_parse_from_scratch() {
    let (mut document, mut syntax) = parsed(Grammar::Rust, RUST);
    // Each edit replaces `length` characters at the start of `needle`, found in the text as the edits before left it.
    let edits = [
        ("y: 0", 0, "z: 1,\n            "),
        ("{}\n", 2, "{\n    let v = vec![\n        1,\n    ];\n}"),
        ("use std::io;\n", 13, ""),
        ("struct", 6, "union"),
        ("/* a", 0, "// gone\n"),
    ];
    for (needle, length, text) in edits {
        let at = document.text().to_string().find(needle).expect("the place of an edit");
        let change = document
            .apply(Edit {
                range_utf16: at..at + length,
                text: text.into(),
            })
            .expect("an edit");
        syntax.edited(&change);
    }
    settle(&mut syntax, &document);
    let (_, fresh) = parsed(Grammar::Rust, &document.text().to_string());
    let (kept, new) = (syntax.tree().expect("a tree"), fresh.tree().expect("a tree"));
    assert_eq!(kept.root_node().to_sexp(), new.root_node().to_sexp());
    assert_eq!(syntax.structure(), fresh.structure());
}

#[test]
fn an_answer_the_document_moved_past_brings_no_structure_but_its_tree_is_used() {
    let mut document = Document::untitled("fn a() {\n}\n");
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(Grammar::Rust));
    let job = syntax.job(document.text(), document.revision()).expect("a parse");
    assert!(
        syntax.job(document.text(), document.revision()).is_none(),
        "one parse at a time"
    );
    let change = document
        .apply(Edit {
            range_utf16: 8..8,
            text: "\n    1\n".into(),
        })
        .expect("an edit");
    syntax.edited(&change);
    assert!(!syntax.take(job.run(), document.revision()));
    assert!(syntax.structure().is_none());
    settle(&mut syntax, &document);
    assert_eq!(folds(&syntax), [(0, 2)]);
}

#[test]
fn a_new_grammar_drops_the_answer_to_the_old_one() {
    let document = Document::untitled("{\n  \"a\": 1\n}\n");
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(Grammar::Json));
    let job = syntax.job(document.text(), document.revision()).expect("a parse");
    syntax.set_grammar(Some(Grammar::JavaScript));
    assert!(!syntax.take(job.run(), document.revision()));
    settle(&mut syntax, &document);
}

#[test]
fn languages_find_their_grammar_by_name_extension_and_the_text_of_a_header() {
    let of = |name: &str, text: &str| {
        let path = Path::new(name);
        Grammar::of(Language::detect(Some(path), text), Some(path), &Text::new(text))
    };
    for (name, grammar) in [
        ("a.rs", Grammar::Rust),
        ("a.go", Grammar::Go),
        ("a.ts", Grammar::TypeScript),
        ("a.tsx", Grammar::Tsx),
        ("a.jsx", Grammar::JavaScript),
        ("a.py", Grammar::Python),
        ("a.json", Grammar::Json),
        ("a.c", Grammar::C),
        ("a.cpp", Grammar::Cpp),
        ("a.m", Grammar::ObjectiveC),
        ("a.mm", Grammar::ObjectiveC),
        ("a.cs", Grammar::CSharp),
        ("a.swift", Grammar::Swift),
        ("a.java", Grammar::Java),
        ("a.php", Grammar::Php),
        ("a.rb", Grammar::Ruby),
        ("a.lua", Grammar::Lua),
        ("a.sh", Grammar::Shell),
        ("a.css", Grammar::Css),
        ("a.scss", Grammar::Scss),
        ("a.html", Grammar::Html),
        ("a.md", Grammar::Markdown),
        ("a.toml", Grammar::Toml),
        ("a.yaml", Grammar::Yaml),
    ] {
        assert_eq!(of(name, ""), Some(grammar), "{name}");
    }
    for name in ["a.less", "a.vue", "a.xml", "a.txt", "a"] {
        assert_eq!(of(name, ""), None, "{name}");
    }
    assert_eq!(of("a.h", "#pragma once\nint f(void);\n"), Some(Grammar::C));
    assert_eq!(of("a.h", "#pragma once\nnamespace a {\n"), Some(Grammar::Cpp));
    assert_eq!(of("a.h", "#import <A/A.h>\n@class B;\n"), Some(Grammar::ObjectiveC));
}

#[test]
fn what_an_answer_replaces_is_handed_out_to_drop_and_an_equal_structure_keeps_its_place() {
    let (mut document, mut syntax) = parsed(Grammar::Rust, "fn a() {\n    1\n}\n");
    assert!(syntax.discard().is_empty(), "the first parse replaced nothing");
    let first = syntax.structure().expect("a structure");
    let change = document
        .apply(Edit {
            range_utf16: 13..14,
            text: "2".into(),
        })
        .expect("an edit");
    syntax.edited(&change);
    settle(&mut syntax, &document);
    let discarded = syntax.discard();
    assert_eq!((discarded.trees.len(), discarded.structures.len()), (1, 1));
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &syntax.structure().expect("a structure")
    ));
    syntax.restart();
    let discarded = syntax.discard();
    assert_eq!((discarded.trees.len(), discarded.structures.len()), (1, 1));
    assert!(syntax.discard().is_empty());
}

#[test]
fn typing_within_a_line_moves_the_outline_but_not_the_folds() {
    let (mut document, mut syntax) = parsed(Grammar::Rust, "fn a() {\n    1\n}\nfn b() {\n    2\n}\n");
    assert!(syntax.folds_moved(), "the first structure brought the folds");
    let first = syntax.structure().expect("a structure");
    let change = document
        .apply(Edit {
            range_utf16: 3..3,
            text: "x".into(),
        })
        .expect("an edit");
    syntax.edited(&change);
    settle(&mut syntax, &document);
    let typed = syntax.structure().expect("a structure");
    assert!(!std::sync::Arc::ptr_eq(&first, &typed), "the outline moved");
    assert!(!syntax.folds_moved());
    let change = document
        .apply(Edit {
            range_utf16: 9..9,
            text: "\n".into(),
        })
        .expect("an edit");
    syntax.edited(&change);
    settle(&mut syntax, &document);
    assert!(syntax.folds_moved());
}

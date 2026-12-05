//! Entry points for the fuzz targets in `fuzz/`.

use ide_document::{Document, Edit};

use crate::{Grammar, Syntax};

/// The grammars a first byte picks, each with a text its edits start from.
const STARTS: [(Grammar, &str); 7] = [
    (Grammar::Rust, "use std::io;\n\nfn main() {\n    let v = [1, 2];\n}\n"),
    (
        Grammar::Go,
        "package main\n\nimport (\n\t\"fmt\"\n)\n\nfunc main() {\n\tfmt.Println(1)\n}\n",
    ),
    (
        Grammar::TypeScript,
        "interface A {\n  b: number;\n}\nconst f = (x: A) => {\n  return x;\n};\n",
    ),
    (
        Grammar::Tsx,
        "export function C() {\n  return <div>\n    <span />\n  </div>;\n}\n",
    ),
    (
        Grammar::JavaScript,
        "class A {\n  m() {\n    return [1,\n      2];\n  }\n}\n",
    ),
    (
        Grammar::Python,
        "import os\n\nclass A:\n    def m(self):\n        return {\n            1: 2,\n        }\n",
    ),
    (
        Grammar::Json,
        "{\n  \"a\": [1, 2],\n  \"b\": {\n    \"c\": null\n  }\n}\n",
    ),
];

/// Edits a text as `bytes` say, each edit followed by an incremental parse, and holds the structure each parse finds
/// to that of a parse from scratch, and the tree to its tree where neither has an error. A first byte picks the
/// grammar; then each edit is a place and a length in two bytes each, a length of new text in one byte and that text.
pub fn incremental(bytes: &[u8]) {
    let Some((&pick, mut rest)) = bytes.split_first() else {
        return;
    };
    let (grammar, start) = STARTS[usize::from(pick) % STARTS.len()];
    let mut document = Document::untitled(start);
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(grammar));
    settle(&mut syntax, &document);
    while let [a, b, c, d, n, tail @ ..] = rest {
        let take = usize::from(*n).min(tail.len());
        let text = String::from_utf8_lossy(&tail[..take]).into_owned();
        rest = &tail[take..];
        let length = document.text().len_utf16();
        let at = usize::from(u16::from_le_bytes([*a, *b])) % (length + 1);
        let end = (at + usize::from(u16::from_le_bytes([*c, *d])) % 16).min(length);
        let Ok(change) = document.apply(Edit {
            range_utf16: at..end,
            text,
        }) else {
            continue;
        };
        syntax.edited(&change);
        // Every other edit waits, so that a parse also starts from a tree more than one edit old.
        if change.revision.get() % 2 == 0 {
            settle(&mut syntax, &document);
            compare(grammar, &syntax, &document);
        }
    }
    settle(&mut syntax, &document);
    compare(grammar, &syntax, &document);
}

/// Parses until the structure is that of the document's revision.
fn settle(syntax: &mut Syntax, document: &Document) {
    if let Some(job) = syntax.job(document.text(), document.revision()) {
        syntax.take(job.run(), document.revision());
    }
}

/// Holds what `syntax` found to a parse of the document from scratch.
fn compare(grammar: Grammar, syntax: &Syntax, document: &Document) {
    let mut fresh = Syntax::default();
    fresh.set_grammar(Some(grammar));
    settle(&mut fresh, document);
    let (Some(kept), Some(new)) = (syntax.tree(), fresh.tree()) else {
        return;
    };
    let (kept, new) = (kept.root_node(), new.root_node());
    assert_eq!(kept.byte_range(), new.byte_range());
    if !kept.has_error() && !new.has_error() {
        assert_eq!(kept.to_sexp(), new.to_sexp());
        assert_eq!(syntax.structure(), fresh.structure());
    }
    let length = document.text().line_count();
    for fold in syntax.structure().iter().flat_map(|structure| structure.folds.clone()) {
        assert!(fold.start < fold.end && fold.end < length, "{fold:?} of {length} lines");
    }
    assert!(syntax.is_current(document.revision()));
}

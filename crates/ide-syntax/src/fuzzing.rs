//! Entry points for the fuzz targets in `fuzz/`.

use ide_document::{Document, Edit};

use crate::{Grammar, Syntax};

/// The grammars a first byte picks, each with a text its edits start from; Markdown's holds the one for its inline text.
const STARTS: [(Grammar, &str); 23] = [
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
    (
        Grammar::C,
        "#include <a.h>\n#define F(x) do { g(x); } while (0)\n\nstatic int add(int a) {\n  return a + 1;\n}\n",
    ),
    (
        Grammar::Cpp,
        "namespace a {\ntemplate <typename T> class Foo : Bar {\n  int get() const { return b::c(1); }\n};\n}\n",
    ),
    (
        Grammar::ObjectiveC,
        "@implementation Foo\n- (void)go:(int)a {\n  NSLog(@\"%d\", a);\n}\n@end\n",
    ),
    (
        Grammar::CSharp,
        "namespace A {\n  class Foo {\n    int Add(int a) => a + 1;\n    string s = $\"x{a}\";\n  }\n}\n",
    ),
    (
        Grammar::Swift,
        "struct Foo {\n    func add(_ a: Int) -> Int {\n        return a + \"\\(b)\".count\n    }\n}\n",
    ),
    (
        Grammar::Java,
        "class Foo {\n  @Override int add(int a) {\n    return this.b(\"x\\n\");\n  }\n}\n",
    ),
    (
        Grammar::Php,
        "<div class=\"a\">\n<?php if ($x): ?>\n<b>x</b>\n<?php endif; ?>\n</div>\n<script>\nlet a = 1;\n</script>\n",
    ),
    (
        Grammar::Ruby,
        "class A\n  def go(x)\n    puts \"a #{x}\"\n    t = <<~EOS\n      hi\n    EOS\n  end\nend\n",
    ),
    (
        Grammar::Lua,
        "local M = {}\nfunction M.go(x)\n  return [[a\n  b]] .. x\nend\n",
    ),
    (
        Grammar::Shell,
        "greet() {\n  if true; then\n    cat <<EOF\nhi $x\nEOF\n  fi\n}\n",
    ),
    (
        Grammar::Css,
        "@media print {\n  .a:hover {\n    color: var(--x);\n  }\n}\n",
    ),
    (
        Grammar::Scss,
        "$a: 1px;\n.b {\n  &:hover {\n    @include c($a);\n  }\n}\n",
    ),
    (
        Grammar::Html,
        "<style>\n.a { color: red }\n</style>\n<script>\nlet a = f(`${1}`);\n</script>\n<p class=\"a\">x</p>\n",
    ),
    (
        Grammar::Markdown,
        "---\na: b\n---\n# One *two*\n\n```rust\nfn a() {}\n```\n\n- `x`\n  > <b>y</b>\n\n<div>\nz\n</div>\n",
    ),
    (Grammar::Toml, "[a.b]\nx = 1\ny = [\n  true,\n]\n"),
    (Grammar::Yaml, "a:\n  - x: 1\n  - &k y\nb: |\n  text\nc: {d: *k}\n"),
];

/// Edits a text as `bytes` say, each edit followed by an incremental parse, and holds the structure each parse finds
/// to that of a parse from scratch, the tree to its tree where neither has an error, and the colours to the lines they are in. A first byte picks the
/// grammar; then each edit is a place and a length in two bytes each, a length of new text in one byte and that text.
pub fn incremental(bytes: &[u8]) {
    let Some((&pick, mut rest)) = bytes.split_first() else {
        return;
    };
    let (grammar, start) = STARTS[usize::from(pick) % STARTS.len()];
    let mut document = Document::untitled(start);
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(grammar));
    syntax.set_coloured(true);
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
        check_colours(&syntax, &document);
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
        let mut early = None;
        let answer = job.run_painting(|painted| early = Some(painted));
        if let Some(painted) = early {
            syntax.take_painted(painted, document.text(), document.revision());
        }
        syntax.take(answer, document.revision());
    }
    let mut rounds = 0;
    while let Some(job) = syntax.paint(document.text(), document.revision(), &(0..1)) {
        syntax.take_painted(job.run(), document.text(), document.revision());
        rounds += 1;
        assert!(rounds <= document.text().line_count() + 1, "colouring comes to no end");
    }
    check_colours(syntax, document);
}

/// Holds that each line's colours are in order, apart and within the line. Whether a colour is that of a parse from
/// scratch is not held, since one that depends on a distant sibling may stay until the line changes.
fn check_colours(syntax: &Syntax, document: &Document) {
    let text = document.text();
    for line in 0..text.line_count() {
        let Some(spans) = syntax.line_colours(line) else {
            continue;
        };
        let content = text.line(line).unwrap_or_default();
        let mut end = 0;
        for span in spans {
            assert!(span.start >= end && span.end > span.start, "{span:?} after {end}");
            end = span.end;
        }
        assert!(
            end as usize <= content.encode_utf16().count() + 2,
            "{end} in {content:?}"
        );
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

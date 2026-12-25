use ide_document::Document;

use super::*;
use crate::Syntax;

/// The text objects of `source` in `grammar` after a parse.
fn parsed(grammar: Grammar, source: &str) -> Vec<TextObject> {
    let document = Document::untitled(source);
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(grammar));
    let job = syntax
        .job(document.text(), document.revision())
        .expect("a parse to run");
    assert!(syntax.take(job.run(), document.revision()));
    syntax.structure().expect("a structure").objects.clone()
}

/// The byte offset of `place` in `source`, whose lines may end in CRLF.
fn offset(source: &str, (line, column): Place) -> usize {
    let start: usize = source.split_inclusive('\n').take(line).map(str::len).sum();
    source[start..]
        .char_indices()
        .nth(column)
        .map_or(source.len(), |(at, _)| start + at)
}

/// The text of each object of `kind`, whole and inside.
fn texts(source: &str, objects: &[TextObject], kind: ObjectKind) -> Vec<(String, Option<String>)> {
    let text = |range: &Range<Place>| source[offset(source, range.start)..offset(source, range.end)].to_string();
    objects
        .iter()
        .filter(|object| object.kind == kind)
        .map(|object| (text(&object.around), object.inner.as_ref().map(text)))
        .collect()
}

fn pair(whole: &str, inner: Option<&str>) -> (String, Option<String>) {
    (whole.to_string(), inner.map(str::to_string))
}

#[test]
fn every_grammars_query_compiles() {
    let markdown = [Grammar::Markdown, Grammar::MarkdownInline];
    for grammar in Grammar::ALL.into_iter().filter(|grammar| !markdown.contains(grammar)) {
        assert!(query(grammar).is_some(), "{grammar:?}");
    }
}

const RUST: &str = "/// Adds one.
/// Twice.
fn add(a: i32) -> i32 {
    let f = |x| x + 1;
    f(a)
}

struct Point {
    x: i32,
}

impl Point {
    fn new() -> Point {
        Point { x: 0 } // origin
    }
}
/* block */
";

#[test]
fn rust_has_functions_closures_types_and_comments_with_their_insides() {
    let objects = parsed(Grammar::Rust, RUST);
    assert_eq!(
        texts(RUST, &objects, ObjectKind::Function),
        [
            pair(
                "fn add(a: i32) -> i32 {\n    let f = |x| x + 1;\n    f(a)\n}",
                Some("let f = |x| x + 1;\n    f(a)")
            ),
            pair("|x| x + 1", Some("x + 1")),
            pair(
                "fn new() -> Point {\n        Point { x: 0 } // origin\n    }",
                Some("Point { x: 0 } // origin")
            ),
        ]
    );
    assert_eq!(
        texts(RUST, &objects, ObjectKind::Class),
        [
            pair("struct Point {\n    x: i32,\n}", Some("x: i32,")),
            pair(
                "impl Point {\n    fn new() -> Point {\n        Point { x: 0 } // origin\n    }\n}",
                Some("fn new() -> Point {\n        Point { x: 0 } // origin\n    }")
            ),
        ]
    );
    assert_eq!(
        texts(RUST, &objects, ObjectKind::Comment),
        [
            pair("/// Adds one.\n/// Twice.", Some("Adds one.\n/// Twice.")),
            pair("// origin", Some("origin")),
            pair("/* block */", Some("block")),
        ]
    );
}

#[test]
fn nested_objects_each_hold_the_ones_inside() {
    let objects = parsed(Grammar::Rust, RUST);
    let functions: Vec<&TextObject> = objects
        .iter()
        .filter(|object| object.kind == ObjectKind::Function)
        .collect();
    let (outer, closure) = (functions[0], functions[1]);
    assert!(outer.around.start <= closure.around.start && closure.around.end <= outer.around.end);
    let inner = outer.inner.as_ref().expect("a body");
    assert!(inner.start <= closure.around.start && closure.around.end <= inner.end);
}

#[test]
fn a_crlf_text_has_the_places_of_its_lf_copy() {
    let crlf = RUST.replace('\n', "\r\n");
    assert_eq!(parsed(Grammar::Rust, &crlf), parsed(Grammar::Rust, RUST));
}

const TYPESCRIPT: &str = "interface Shape {
  area(): number;
}

class Square implements Shape {
  constructor(private side: number) {}
  area(): number {
    return this.side * this.side;
  }
}

const twice = (n: number) => n * 2;
// done
";

#[test]
fn typescript_has_methods_arrows_classes_and_interfaces() {
    let objects = parsed(Grammar::TypeScript, TYPESCRIPT);
    assert_eq!(
        texts(TYPESCRIPT, &objects, ObjectKind::Function),
        [
            pair("constructor(private side: number) {}", None),
            pair(
                "area(): number {\n    return this.side * this.side;\n  }",
                Some("return this.side * this.side;")
            ),
            pair("(n: number) => n * 2", Some("n * 2")),
        ]
    );
    let classes = texts(TYPESCRIPT, &objects, ObjectKind::Class);
    assert_eq!(
        classes[0],
        pair("interface Shape {\n  area(): number;\n}", Some("area(): number;"))
    );
    assert!(classes[1].0.starts_with("class Square implements Shape {"));
    assert_eq!(classes.len(), 2);
    assert_eq!(
        texts(TYPESCRIPT, &objects, ObjectKind::Comment),
        [pair("// done", Some("done"))]
    );
    assert_eq!(parsed(Grammar::Tsx, TYPESCRIPT), objects);
}

const GO: &str = "package main

type Point struct {
\tX int
}

type (
\tA struct{ v int }
\tB interface {
\t\tM()
\t}
)

func (p Point) Len() int {
\treturn p.X
}

func main() {
\tf := func() {}
\tf()
}
";

#[test]
fn go_has_functions_methods_literals_and_types_alone_or_grouped() {
    let objects = parsed(Grammar::Go, GO);
    assert_eq!(
        texts(GO, &objects, ObjectKind::Function),
        [
            pair("func (p Point) Len() int {\n\treturn p.X\n}", Some("return p.X")),
            pair(
                "func main() {\n\tf := func() {}\n\tf()\n}",
                Some("f := func() {}\n\tf()")
            ),
            pair("func() {}", None),
        ]
    );
    assert_eq!(
        texts(GO, &objects, ObjectKind::Class),
        [
            pair("type Point struct {\n\tX int\n}", Some("X int")),
            pair("A struct{ v int }", Some("v int")),
            pair("B interface {\n\t\tM()\n\t}", Some("M()")),
        ]
    );
}

const PYTHON: &str = "import os

# first
# second
@decorator
def f(a):
    return lambda x: x + a


class A:
    def m(self):
        pass
";

#[test]
fn python_keeps_the_decorators_and_runs_of_comments_together() {
    let objects = parsed(Grammar::Python, PYTHON);
    assert_eq!(
        texts(PYTHON, &objects, ObjectKind::Function),
        [
            pair(
                "@decorator\ndef f(a):\n    return lambda x: x + a",
                Some("return lambda x: x + a")
            ),
            pair("lambda x: x + a", Some("x + a")),
            pair("def m(self):\n        pass", Some("pass")),
        ]
    );
    assert_eq!(
        texts(PYTHON, &objects, ObjectKind::Class),
        [pair(
            "class A:\n    def m(self):\n        pass",
            Some("def m(self):\n        pass")
        )]
    );
    assert_eq!(
        texts(PYTHON, &objects, ObjectKind::Comment),
        [pair("# first\n# second", Some("first\n# second"))]
    );
}

#[test]
fn javascript_and_json_find_what_their_grammars_have() {
    let script = "function a() {\n  return 1;\n}\n/** doc */\n";
    let objects = parsed(Grammar::JavaScript, script);
    assert_eq!(
        texts(script, &objects, ObjectKind::Function),
        [pair("function a() {\n  return 1;\n}", Some("return 1;"))]
    );
    assert_eq!(
        texts(script, &objects, ObjectKind::Comment),
        [pair("/** doc */", Some("doc"))]
    );
    let json = "{\n  // note\n  \"a\": 1\n}\n";
    let objects = parsed(Grammar::Json, json);
    assert_eq!(
        texts(json, &objects, ObjectKind::Comment),
        [pair("// note", Some("note"))]
    );
}

#[test]
fn the_languages_of_e552_have_functions_classes_and_comments() {
    for (grammar, source, function, class, comment) in [
        (
            Grammar::Cpp,
            "// c\nclass A {\n  int f() { return 1; }\n};\n",
            Some("return 1;"),
            Some("int f() { return 1; }"),
            "c",
        ),
        (
            Grammar::Java,
            "/* c */\nclass A {\n  int f() { return 1; }\n}\n",
            Some("return 1;"),
            Some("int f() { return 1; }"),
            "c",
        ),
        (
            Grammar::Ruby,
            "# c\nclass A\n  def f\n    1\n  end\nend\n",
            Some("1"),
            Some("def f\n    1\n  end"),
            "c",
        ),
        (
            Grammar::Lua,
            "--[[ c ]]\nfunction f()\n  g()\nend\n",
            Some("g()"),
            None,
            "c",
        ),
        (Grammar::Shell, "# c\nf() {\n  g\n}\n", Some("g"), None, "c"),
        (Grammar::Html, "<!-- c -->\n<p></p>\n", None, None, "c"),
    ] {
        let objects = parsed(grammar, source);
        let inner = |kind| {
            texts(source, &objects, kind)
                .into_iter()
                .next()
                .and_then(|(_, inner)| inner)
        };
        assert_eq!(inner(ObjectKind::Function).as_deref(), function, "{grammar:?}");
        assert_eq!(inner(ObjectKind::Class).as_deref(), class, "{grammar:?}");
        assert_eq!(inner(ObjectKind::Comment).as_deref(), Some(comment), "{grammar:?}");
    }
}

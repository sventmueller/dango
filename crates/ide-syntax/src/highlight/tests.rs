use std::ops::Range;

use ide_document::Document;
use ide_theme::Code;

use super::{LONGEST_LINE, queries};
use crate::{Grammar, Span, Syntax};

/// `text` in `grammar` with the colours of all its lines.
fn coloured(grammar: Grammar, text: &str) -> (Document, Syntax) {
    showing(grammar, text, 0..200)
}

/// As [`coloured`], with the lines `visible` on screen.
fn showing(grammar: Grammar, text: &str, visible: Range<usize>) -> (Document, Syntax) {
    let document = Document::untitled(text);
    let mut syntax = Syntax::default();
    syntax.set_grammar(Some(grammar));
    syntax.set_coloured(true);
    let job = syntax.job(document.text(), document.revision()).expect("a parse");
    let mut early = None;
    let answer = job
        .showing(visible.clone())
        .run_painting(|painted| early = Some(painted));
    syntax.take_painted(early.expect("colours"), document.text(), document.revision());
    assert!(syntax.take(answer, document.revision()));
    while let Some(job) = syntax.paint(document.text(), document.revision(), &visible) {
        syntax.take_painted(job.run(), document.text(), document.revision());
    }
    (document, syntax)
}

fn cut(text: &str, line: usize, span: &Span) -> String {
    let units: Vec<u16> = text.split('\n').nth(line).expect("a line").encode_utf16().collect();
    String::from_utf16_lossy(&units[span.start as usize..span.end as usize])
}

/// The coloured stretches of `line` with their text, white space alone left out.
fn words(text: &str, syntax: &Syntax, line: usize) -> Vec<(String, Code)> {
    syntax
        .line_colours(line)
        .unwrap_or_else(|| panic!("line {line} is left to the lexer"))
        .iter()
        .map(|span| (cut(text, line, span).trim().to_string(), span.code))
        .filter(|(word, _)| !word.is_empty())
        .collect()
}

/// Holds that in `text`, written in `grammar`, each word on its line has its colour.
fn expect(grammar: Grammar, text: &str, expected: &[(usize, &str, Code)]) {
    let (_, syntax) = coloured(grammar, text);
    for (line, word, code) in expected {
        let words = words(text, &syntax, *line);
        assert!(
            words.contains(&((*word).to_string(), *code)),
            "{grammar:?}: no {word} as {code:?} in {words:?}"
        );
    }
}

/// Holds that every line's stretches are in order, apart and within the line.
fn check_spans(text: &str, syntax: &Syntax) {
    for (line, content) in text.split('\n').enumerate() {
        let length = content.encode_utf16().count();
        let mut end = 0;
        for span in syntax.line_colours(line).into_iter().flatten() {
            assert!(
                span.start >= end && span.end > span.start,
                "{span:?} after column {end} of line {line}"
            );
            end = span.end;
        }
        assert!(end as usize <= length, "column {end} of {length} in line {line}");
    }
}

/// A word on a line and what it is.
type Word = (usize, &'static str, Code);

/// A small text in each language and what some of its words are.
const SAMPLES: &[(Grammar, &str, &[Word])] = &[
    (
        Grammar::Rust,
        "/// Doc\nfn main() {\n    let x = 12;\n}\nconst MAX: usize = 3;\n",
        &[
            (0, "/// Doc", Code::CommentDoc),
            (1, "fn", Code::Keyword),
            (1, "main", Code::Function),
            (2, "12", Code::Number),
            (4, "MAX", Code::Constant),
            (4, "usize", Code::TypeBuiltin),
        ],
    ),
    (
        Grammar::Go,
        "package main\nfunc (t *T) Run() string {\n\treturn fmt.Sprint(\"a\")\n}\n",
        &[
            (0, "package", Code::Keyword),
            (1, "Run", Code::FunctionMethod),
            (1, "string", Code::Type),
            (2, "Sprint", Code::FunctionMethod),
            (2, "\"a\"", Code::String),
        ],
    ),
    (
        Grammar::TypeScript,
        "interface A { b: number }\nconst f = (x: A): this => g(x, `a ${x}`);\n",
        &[
            (0, "interface", Code::Keyword),
            (0, "number", Code::TypeBuiltin),
            (1, "f", Code::Function),
            (1, "this", Code::VariableSpecial),
            (1, "g", Code::Function),
            (1, "${", Code::PunctuationSpecial),
        ],
    ),
    (
        Grammar::Tsx,
        "const a = <div className=\"x\">hi</div>;\n",
        &[
            (0, "div", Code::Tag),
            (0, "className", Code::Attribute),
            (0, "\"x\"", Code::String),
        ],
    ),
    (
        Grammar::JavaScript,
        "class A { run() { return this.b(1); } }\n",
        &[
            (0, "class", Code::Keyword),
            (0, "run", Code::FunctionMethod),
            (0, "this", Code::VariableSpecial),
            (0, "1", Code::Number),
        ],
    ),
    (
        Grammar::Python,
        "# c\ndef go(x: int):\n    return len(\"a\")\n",
        &[
            (0, "# c", Code::Comment),
            (1, "go", Code::Function),
            (1, "int", Code::Type),
            (2, "len", Code::FunctionBuiltin),
        ],
    ),
    (
        Grammar::Json,
        "{\"a\": [1, true, \"x\"]}\n",
        &[
            (0, "\"a\"", Code::Property),
            (0, "1", Code::Number),
            (0, "true", Code::ConstantBuiltin),
            (0, "\"x\"", Code::String),
        ],
    ),
    (
        Grammar::C,
        "#include <a.h>\n#define TWICE(x) do { f(x); } while (0)\nstatic int add(int a) { return a + 1; }\nstruct p { bool b; };\nint g(void) { goto end; }\n",
        &[
            (0, "#include", Code::Keyword),
            (0, "<a.h>", Code::String),
            (1, "TWICE", Code::Function),
            (1, "while", Code::Keyword),
            (2, "int", Code::Type),
            (2, "add", Code::Function),
            (3, "b", Code::Property),
            (4, "goto", Code::Keyword),
        ],
    ),
    (
        Grammar::Cpp,
        "namespace a {\nclass Foo : public Bar { public: ~Foo(); };\n}\nint a::Foo::get() const { return std::move(x) == nullptr || true; }\n",
        &[
            (0, "namespace", Code::Keyword),
            (0, "a", Code::Namespace),
            (1, "Foo", Code::Type),
            (1, "public", Code::Keyword),
            (3, "get", Code::Function),
            (3, "std", Code::Namespace),
            (3, "move", Code::Function),
            (3, "true", Code::Boolean),
        ],
    ),
    (
        Grammar::ObjectiveC,
        "#import <A/A.h>\n@interface Foo : NSObject\n- (void)go:(int)a;\n@end\nint f(void) { NSLog(@\"x\"); return 1; }\n",
        &[
            (0, "#import", Code::Keyword),
            (1, "@interface", Code::Keyword),
            (1, "Foo", Code::Type),
            (2, "go:", Code::FunctionMethod),
            (2, "a", Code::VariableParameter),
            (4, "NSLog", Code::Function),
            (4, "\"x\"", Code::String),
        ],
    ),
    (
        Grammar::CSharp,
        "using System;\nclass Foo : Bar {\n  public int Add(int a) => a + 1;\n  string s = $\"x{a}\";\n}\n",
        &[
            (0, "using", Code::Keyword),
            (1, "Foo", Code::Type),
            (2, "int", Code::TypeBuiltin),
            (2, "Add", Code::Function),
            (2, "a", Code::VariableParameter),
            (3, "s", Code::Property),
        ],
    ),
    (
        Grammar::Swift,
        "/// Doc\nfinal class Foo: Bar {\n    func add(_ a: Int) -> Int { return a + 1 }\n    let s = \"a \\(b)\"\n}\n",
        &[
            (0, "/// Doc", Code::CommentDoc),
            (1, "class", Code::Keyword),
            (1, "Foo", Code::Type),
            (2, "add", Code::FunctionMethod),
            (2, "Int", Code::Type),
            (3, "\\(", Code::PunctuationSpecial),
        ],
    ),
    (
        Grammar::Java,
        "@Deprecated\npublic class Foo {\n  int add(String a) { return this.b(1); }\n}\n",
        &[
            (0, "Deprecated", Code::Attribute),
            (1, "Foo", Code::Type),
            (2, "int", Code::TypeBuiltin),
            (2, "add", Code::FunctionMethod),
            (2, "this", Code::VariableSpecial),
        ],
    ),
    (
        Grammar::Php,
        "<?php\nclass Foo extends Bar {\n  public function go(int $a) { return strlen(\"x\"); }\n}\n",
        &[
            (0, "<?php", Code::Tag),
            (1, "Foo", Code::Type),
            (1, "Bar", Code::Type),
            (2, "go", Code::FunctionMethod),
            (2, "strlen", Code::Function),
        ],
    ),
    (
        Grammar::Ruby,
        "module M\n  def go(x)\n    puts \"a #{x}\", :b\n  end\nend\n",
        &[
            (0, "module", Code::Keyword),
            (1, "go", Code::FunctionMethod),
            (1, "x", Code::VariableParameter),
            (2, "#{", Code::PunctuationSpecial),
            (2, ":b", Code::StringSpecialSymbol),
        ],
    ),
    (
        Grammar::Lua,
        "-- c\nlocal function add(a)\n  return a + 1\nend\n",
        &[
            (0, "-- c", Code::Comment),
            (1, "local", Code::Keyword),
            (1, "add", Code::Function),
            (1, "a", Code::VariableParameter),
            (2, "1", Code::Number),
        ],
    ),
    (
        Grammar::Shell,
        "greet() {\n  local x=1\n  if true; then echo -n \"$x\"; fi\n}\n",
        &[
            (0, "greet", Code::Function),
            (1, "local", Code::Keyword),
            (1, "1", Code::Number),
            (2, "then", Code::Keyword),
            (2, "echo", Code::Function),
            (2, "-n", Code::Constant),
        ],
    ),
    (
        Grammar::Css,
        "li:hover, .a { color: var(--x); margin: 1px }\n@media print {}\n",
        &[
            (0, "li", Code::Tag),
            (0, "hover", Code::Attribute),
            (0, "color", Code::Property),
            (0, "var", Code::Function),
            (0, "1", Code::Number),
            (1, "@media", Code::Keyword),
        ],
    ),
    (
        Grammar::Scss,
        "// c\n.a {\n  &:hover { @include box($b); }\n  width: 2px;\n}\n",
        &[
            (0, "// c", Code::Comment),
            (2, "@include", Code::Keyword),
            (2, "box", Code::Function),
            (3, "width", Code::Property),
            (3, "2", Code::Number),
        ],
    ),
    (
        Grammar::Html,
        "<!-- c -->\n<a href=\"x\">T</a>\n",
        &[
            (0, "<!-- c -->", Code::Comment),
            (1, "a", Code::Tag),
            (1, "href", Code::Attribute),
            (1, "\"x\"", Code::String),
        ],
    ),
    (
        Grammar::Markdown,
        "# One\n\nText **bold** `code` [a](http://b)\n",
        &[
            (0, "One", Code::Title),
            (2, "bold", Code::EmphasisStrong),
            (2, "code", Code::TextLiteral),
            (2, "a", Code::LinkText),
            (2, "http://b", Code::LinkUri),
        ],
    ),
    (
        Grammar::Toml,
        "[package]\nname=\"a\"\nok=true\n",
        &[
            (0, "package", Code::Type),
            (1, "name", Code::Property),
            (1, "\"a\"", Code::String),
            (2, "true", Code::Boolean),
        ],
    ),
    (
        Grammar::Yaml,
        "# c\na: 1\nb: [x, true]\nc: &k y\n",
        &[
            (0, "# c", Code::Comment),
            (1, "a", Code::Property),
            (1, "1", Code::Number),
            (2, "true", Code::Boolean),
            (3, "k", Code::Label),
        ],
    ),
];

#[test]
fn every_grammars_queries_compile() {
    for grammar in Grammar::ALL {
        assert!(queries::of(grammar).is_some(), "{grammar:?}");
    }
}

#[test]
fn every_grammar_colours_a_sample() {
    for grammar in Grammar::ALL {
        // Its text only occurs inside Markdown's.
        let sampled = SAMPLES.iter().any(|(of, ..)| *of == grammar) || grammar == Grammar::MarkdownInline;
        assert!(sampled, "{grammar:?} has no sample");
    }
    for (grammar, text, expected) in SAMPLES {
        expect(*grammar, text, expected);
    }
}

#[test]
fn broken_text_gets_stretches_within_its_lines() {
    for (grammar, text, _) in SAMPLES {
        for end in (0..text.len()).step_by(3).filter(|end| text.is_char_boundary(*end)) {
            let broken = format!("{}ä😀\u{0}\"{{", &text[..end]);
            let (_, syntax) = coloured(*grammar, &broken);
            check_spans(&broken, &syntax);
        }
    }
}

#[test]
fn html_colours_its_styles_and_scripts_in_their_own_languages() {
    let text = "<style>\n.a { color: red }\n</style>\n<script>\nlet a = f(1);\n</script>\n";
    expect(
        Grammar::Html,
        text,
        &[
            (0, "style", Code::Tag),
            (1, "color", Code::Property),
            (4, "let", Code::Keyword),
            (4, "f", Code::Function),
            (5, "script", Code::Tag),
        ],
    );
}

#[test]
fn the_html_around_php_is_one_text_with_what_is_embedded_in_it() {
    let text =
        "<div class=\"a\">\n<?php if ($x): ?>\n<b>x</b>\n<?php endif; ?>\n</div>\n<script>\nlet a = 1;\n</script>\n";
    expect(
        Grammar::Php,
        text,
        &[
            (0, "class", Code::Attribute),
            (1, "if", Code::Keyword),
            (2, "b", Code::Tag),
            (4, "div", Code::Tag),
            (6, "let", Code::Keyword),
        ],
    );
}

#[test]
fn markdown_colours_its_front_matter_its_fences_and_its_html() {
    let text = "---\ntitle: x\n---\n\n```rust\nfn main() {}\n```\n\n> quote *em*\n\n<div>\nx\n</div>\n";
    expect(
        Grammar::Markdown,
        text,
        &[
            (1, "title", Code::Property),
            (5, "fn", Code::Keyword),
            (5, "main", Code::Function),
            (8, "em", Code::Emphasis),
            (10, "div", Code::Tag),
            (12, "div", Code::Tag),
        ],
    );
}

#[test]
fn a_fence_in_an_unknown_language_is_left_to_the_lexer() {
    let (_, syntax) = coloured(Grammar::Markdown, "# T\n\n```kotlin\nfun a() {}\n```\n\nText\n");
    assert!(syntax.line_colours(3).is_none());
    assert!(syntax.line_colours(0).is_some() && syntax.line_colours(6).is_some());
}

#[test]
fn a_line_the_scss_grammar_fails_on_is_left_to_the_lexer() {
    let (_, syntax) = coloured(Grammar::Scss, "$a: 1px;\n\n.a { color: }}\n}\n");
    assert!(syntax.line_colours(2).is_none());
    assert!(syntax.line_colours(0).is_some());
}

#[test]
fn a_tagged_template_is_coloured_in_the_language_of_its_tag() {
    expect(
        Grammar::TypeScript,
        "const s = css`a { color: red }`;\n",
        &[(0, "color", Code::Property), (0, "css", Code::Function)],
    );
}

#[test]
fn a_very_long_line_is_left_to_the_lexer_and_its_neighbours_are_not() {
    let long = "a();".repeat(LONGEST_LINE / 4 + 1);
    let text = format!("let b = 1;\n{long}\nlet c = 2;\n");
    let (_, syntax) = coloured(Grammar::JavaScript, &text);
    assert!(syntax.line_colours(1).is_none());
    assert_eq!(words(&text, &syntax, 0)[0], ("let".to_string(), Code::Keyword));
    assert_eq!(words(&text, &syntax, 2)[0], ("let".to_string(), Code::Keyword));
}

#[test]
fn pieces_beyond_the_bound_are_left_to_the_lexer() {
    let text = "<style>a{}</style>\n".repeat(2_500);
    let (_, syntax) = showing(Grammar::Html, &text, 0..2_500);
    assert!(syntax.line_colours(2_400).is_none());
    check_spans(&text, &syntax);
}

#[test]
fn embedded_languages_nest_only_so_deep() {
    let mut text = "x".to_string();
    for depth in 0..6 {
        let fence = "`".repeat(3 + depth);
        text = format!("{fence}markdown\n{text}\n{fence}\n");
    }
    let (_, syntax) = coloured(Grammar::Markdown, &text);
    check_spans(&text, &syntax);
}

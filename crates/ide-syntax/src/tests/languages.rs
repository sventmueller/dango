//! The folds and the outline of a small text in each of the languages without a lexer (E552).

use super::{folds, parsed};
use crate::{Grammar, Kind};

/// A language, a text, the lines that fold, and the symbols with how deep they are.
type Case = (
    Grammar,
    &'static str,
    &'static [(usize, usize)],
    &'static [(&'static str, Kind, usize)],
);

const CASES: &[Case] = &[
    (
        Grammar::C,
        "#include <a.h>\n#include <b.h>\n\n/* a\n   b */\nstruct point {\n  int x;\n};\nenum color { RED };\n#ifdef X\nint y;\n#endif\nint add(int a) {\n  switch (a) {\n  case 1:\n    return 2;\n  }\n  return a;\n}\n",
        &[(0, 1), (3, 4), (5, 6), (9, 10), (12, 17), (13, 15)],
        &[
            ("point", Kind::Struct, 0),
            ("color", Kind::Enum, 0),
            ("add", Kind::Function, 0),
        ],
    ),
    (
        Grammar::Cpp,
        "namespace a {\nclass Foo {\n public:\n  int get() {\n    return 1;\n  }\n};\n}\n\nint a::Foo::set() {\n  return 2;\n}\n",
        &[(0, 6), (1, 5), (3, 4), (9, 10)],
        &[
            ("a", Kind::Module, 0),
            ("Foo", Kind::Class, 1),
            ("get", Kind::Method, 2),
            ("a::Foo::set", Kind::Method, 0),
        ],
    ),
    (
        Grammar::ObjectiveC,
        "@interface Foo : NSObject\n- (void)go:(int)a with:(int)b;\n@end\n\n@implementation Foo\n- (void)go:(int)a with:(int)b {\n  f();\n}\n@end\n",
        &[(0, 1), (4, 7), (5, 6)],
        &[
            ("Foo", Kind::Class, 0),
            ("go:with:", Kind::Method, 1),
            ("Foo", Kind::Impl, 0),
            ("go:with:", Kind::Method, 1),
        ],
    ),
    (
        Grammar::CSharp,
        "using System;\nusing System.Linq;\n\nnamespace A {\n  class Foo {\n    int Add(int a) {\n      return a;\n    }\n  }\n  interface I {}\n}\n",
        &[(0, 1), (3, 9), (4, 7), (5, 6)],
        &[
            ("A", Kind::Module, 0),
            ("Foo", Kind::Class, 1),
            ("Add", Kind::Method, 2),
            ("I", Kind::Interface, 1),
        ],
    ),
    (
        Grammar::Swift,
        "import A\nimport B\n\nstruct Foo {\n    func add(a: Int) -> Int {\n        return a\n    }\n}\n\nextension Foo {}\nprotocol P {}\n",
        &[(0, 1), (3, 6), (4, 5)],
        &[
            ("Foo", Kind::Struct, 0),
            ("add", Kind::Method, 1),
            ("extension Foo", Kind::Impl, 0),
            ("P", Kind::Interface, 0),
        ],
    ),
    (
        Grammar::Java,
        "import a.B;\nimport a.C;\n\nclass Foo {\n  int add(int a) {\n    return a;\n  }\n}\ninterface I {}\n",
        &[(0, 1), (3, 6), (4, 5)],
        &[
            ("Foo", Kind::Class, 0),
            ("add", Kind::Method, 1),
            ("I", Kind::Interface, 0),
        ],
    ),
    (
        Grammar::Php,
        "<?php\nuse A\\B;\nuse A\\C;\n\nclass Foo {\n  function go() {\n    return 1;\n  }\n}\nfunction top() {}\n",
        &[(1, 2), (4, 7), (5, 6)],
        &[
            ("Foo", Kind::Class, 0),
            ("go", Kind::Method, 1),
            ("top", Kind::Function, 0),
        ],
    ),
    (
        Grammar::Ruby,
        "module M\n  class A\n    MAX = 1\n    def go\n      1\n    end\n  end\nend\n",
        &[(0, 6), (1, 5), (3, 4)],
        &[
            ("M", Kind::Module, 0),
            ("A", Kind::Class, 1),
            ("MAX", Kind::Const, 2),
            ("go", Kind::Method, 2),
        ],
    ),
    (
        Grammar::Lua,
        "local M = {}\nfunction M.go(x)\n  return x\nend\nlocal function add()\n  return 1\nend\n",
        &[(1, 2), (4, 5)],
        &[("M.go", Kind::Method, 0), ("add", Kind::Function, 0)],
    ),
    (
        Grammar::Shell,
        "greet() {\n  if true; then\n    echo\n  fi\n}\n",
        &[(0, 3), (1, 2)],
        &[("greet", Kind::Function, 0)],
    ),
    (
        Grammar::Css,
        "@media print {\n  .a {\n    color: red;\n  }\n}\n",
        &[(0, 3), (1, 2)],
        &[],
    ),
    (
        Grammar::Scss,
        ".a {\n  .b {\n    color: red;\n  }\n}\n",
        &[(0, 3), (1, 2)],
        &[],
    ),
    (
        Grammar::Html,
        "<html>\n<body>\n<!-- a\nb -->\n<p>\nx\n</p>\n</body>\n</html>\n",
        &[(0, 7), (1, 6), (2, 3), (4, 5)],
        &[],
    ),
    (
        Grammar::Markdown,
        "# One\n\ntext\n\n## Sub\n\n```rust\nfn a() {}\n```\n\n# Two\n\ntext\n",
        &[(0, 8), (4, 8), (6, 8), (10, 12)],
        &[
            ("One", Kind::Section, 0),
            ("Sub", Kind::Section, 1),
            ("Two", Kind::Section, 0),
        ],
    ),
    (
        Grammar::Toml,
        "[a]\nx = 1\ny = [\n  1,\n]\n\n[b.c]\nz = 2\n",
        &[(0, 4), (2, 3), (6, 7)],
        &[("a", Kind::Module, 0), ("b.c", Kind::Module, 0)],
    ),
    (
        Grammar::Yaml,
        "a:\n  - x\n  - y\nb: |\n  text\n  more\n",
        &[(0, 2), (3, 5)],
        &[],
    ),
];

#[test]
fn each_language_folds_its_blocks_and_lists_its_symbols() {
    for (grammar, text, expected, outline) in CASES {
        let (_, syntax) = parsed(*grammar, text);
        assert_eq!(folds(&syntax), *expected, "{grammar:?}");
        let structure = syntax.structure().expect("a structure");
        let found: Vec<_> = structure
            .outline
            .iter()
            .map(|symbol| (symbol.name.as_str(), symbol.kind, symbol.depth))
            .collect();
        assert_eq!(found, *outline, "{grammar:?}");
    }
}

#[test]
fn broken_and_deeply_nested_text_still_gives_a_structure() {
    for (grammar, text, ..) in CASES {
        for end in (0..text.len()).step_by(5) {
            let (document, syntax) = parsed(*grammar, &text[..end]);
            let count = document.text().line_count();
            assert!(
                folds(&syntax).iter().all(|(start, end)| start < end && *end < count),
                "{grammar:?}"
            );
        }
        let (_, syntax) = parsed(*grammar, &"{ ( [ class a { ".repeat(3_000));
        assert!(syntax.structure().is_some(), "{grammar:?}");
    }
}

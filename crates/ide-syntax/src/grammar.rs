//! The languages Tree-sitter parses here, which of them a document is written in, and the kinds of their nodes that
//! fold.

use std::path::Path;

use ide_document::syntax::Language;

/// A language with a Tree-sitter grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grammar {
    /// Rust.
    Rust,
    /// Go.
    Go,
    /// TypeScript without JSX.
    TypeScript,
    /// TypeScript with JSX.
    Tsx,
    /// JavaScript, with JSX.
    JavaScript,
    /// Python.
    Python,
    /// JSON.
    Json,
}

/// The kinds of a grammar's nodes that fold, and how.
pub(crate) struct Rules {
    /// Nodes between brackets: they fold from their first line, and the line of the closing bracket stays visible
    /// when nothing but space comes before it.
    pub(crate) bracketed: &'static [&'static str],
    /// Nodes that fold over all their lines, such as a block comment or a string.
    pub(crate) spans: &'static [&'static str],
    /// Comments, of which a run on consecutive lines folds together.
    pub(crate) comments: &'static [&'static str],
    /// Imports, of which a run of siblings folds together.
    pub(crate) imports: &'static [&'static str],
    /// Bodies after a header's colon, as Python's: they fold under the header's last line.
    pub(crate) indented: &'static [&'static str],
}

const RUST: Rules = Rules {
    bracketed: &[
        "block",
        "declaration_list",
        "field_declaration_list",
        "ordered_field_declaration_list",
        "enum_variant_list",
        "match_block",
        "token_tree",
        "use_list",
        "array_expression",
        "field_initializer_list",
        "parameters",
        "arguments",
    ],
    spans: &["block_comment", "raw_string_literal", "string_literal"],
    comments: &["line_comment"],
    imports: &["use_declaration", "extern_crate_declaration"],
    indented: &[],
};

const GO: Rules = Rules {
    bracketed: &[
        "block",
        "field_declaration_list",
        "interface_type",
        "literal_value",
        "import_spec_list",
        "const_declaration",
        "var_declaration",
        "type_declaration",
        "expression_switch_statement",
        "type_switch_statement",
        "select_statement",
        "parameter_list",
        "argument_list",
    ],
    spans: &["raw_string_literal"],
    comments: &["comment"],
    imports: &["import_declaration"],
    indented: &[],
};

/// TypeScript's, TSX's and JavaScript's, whose grammars share these kinds.
const SCRIPT: Rules = Rules {
    bracketed: &[
        "statement_block",
        "class_body",
        "object",
        "array",
        "object_pattern",
        "array_pattern",
        "interface_body",
        "object_type",
        "enum_body",
        "switch_body",
        "named_imports",
        "arguments",
        "formal_parameters",
    ],
    spans: &["template_string", "jsx_element", "jsx_self_closing_element"],
    comments: &["comment"],
    imports: &["import_statement"],
    indented: &[],
};

const PYTHON: Rules = Rules {
    bracketed: &["dictionary", "list", "set", "tuple", "argument_list", "parameters"],
    spans: &["string"],
    comments: &["comment"],
    imports: &["import_statement", "import_from_statement", "future_import_statement"],
    indented: &["block"],
};

const JSON: Rules = Rules {
    bracketed: &["object", "array"],
    spans: &[],
    comments: &["comment"],
    imports: &[],
    indented: &[],
};

impl Grammar {
    /// The grammar of a document coloured as `language` whose file is `path`; `None` for a language without one.
    pub fn of(language: Option<Language>, path: Option<&Path>) -> Option<Grammar> {
        let tsx = path
            .and_then(Path::extension)
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("tsx"));
        Some(match language?.name() {
            "rust" => Grammar::Rust,
            "go" => Grammar::Go,
            "typescript" if tsx => Grammar::Tsx,
            "typescript" => Grammar::TypeScript,
            "javascript" => Grammar::JavaScript,
            "python" => Grammar::Python,
            "json" => Grammar::Json,
            _ => return None,
        })
    }

    /// Tree-sitter's language.
    pub(crate) fn language(self) -> tree_sitter::Language {
        match self {
            Grammar::Rust => tree_sitter_rust::LANGUAGE.into(),
            Grammar::Go => tree_sitter_go::LANGUAGE.into(),
            Grammar::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Grammar::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Grammar::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Grammar::Python => tree_sitter_python::LANGUAGE.into(),
            Grammar::Json => tree_sitter_json::LANGUAGE.into(),
        }
    }

    /// What folds in it.
    pub(crate) fn rules(self) -> &'static Rules {
        match self {
            Grammar::Rust => &RUST,
            Grammar::Go => &GO,
            Grammar::TypeScript | Grammar::Tsx | Grammar::JavaScript => &SCRIPT,
            Grammar::Python => &PYTHON,
            Grammar::Json => &JSON,
        }
    }
}

//! The kinds of each grammar's nodes that fold.

use super::Grammar;

/// The kinds of a grammar's nodes that fold, and how.
pub(crate) struct Rules {
    /// Nodes between brackets, or between a header and a closing keyword or tag: they fold from their first line, and
    /// the line of what closes them stays visible when nothing but space comes before it.
    pub(crate) bracketed: &'static [&'static str],
    /// Nodes that fold over all their lines, such as a block comment or a string.
    pub(crate) spans: &'static [&'static str],
    /// Comments, of which a run on consecutive lines folds together.
    pub(crate) comments: &'static [&'static str],
    /// Imports, of which a run of siblings folds together.
    pub(crate) imports: &'static [&'static str],
    /// Bodies after a header's colon, as Python's: they fold under the header's last line.
    pub(crate) indented: &'static [&'static str],
    /// Nodes that fold over all their lines when they begin with a heading, as Markdown's sections.
    pub(crate) headed: &'static [&'static str],
}

const NONE: Rules = Rules {
    bracketed: &[],
    spans: &[],
    comments: &["comment"],
    imports: &[],
    indented: &[],
    headed: &[],
};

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
    ..NONE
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
    ..NONE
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
    ..NONE
};

const PYTHON: Rules = Rules {
    bracketed: &["dictionary", "list", "set", "tuple", "argument_list", "parameters"],
    spans: &["string"],
    comments: &["comment"],
    imports: &["import_statement", "import_from_statement", "future_import_statement"],
    indented: &["block"],
    ..NONE
};

const JSON: Rules = Rules {
    bracketed: &["object", "array"],
    ..NONE
};

const C: Rules = Rules {
    bracketed: &[
        "compound_statement",
        "field_declaration_list",
        "enumerator_list",
        "initializer_list",
        "declaration_list",
        "argument_list",
        "parameter_list",
        "preproc_if",
        "preproc_ifdef",
    ],
    imports: &["preproc_include"],
    ..NONE
};

const CPP: Rules = Rules {
    bracketed: &[
        "compound_statement",
        "field_declaration_list",
        "enumerator_list",
        "initializer_list",
        "declaration_list",
        "argument_list",
        "parameter_list",
        "preproc_if",
        "preproc_ifdef",
    ],
    spans: &["raw_string_literal"],
    imports: &["preproc_include", "using_declaration"],
    ..NONE
};

const OBJECTIVE_C: Rules = Rules {
    bracketed: &[
        "class_interface",
        "class_implementation",
        "protocol_declaration",
        "compound_statement",
        "field_declaration_list",
        "enumerator_list",
        "initializer_list",
        "array_literal",
        "dictionary_literal",
        "argument_list",
        "message_expression",
        "preproc_if",
        "preproc_ifdef",
    ],
    imports: &["preproc_include", "module_import"],
    ..NONE
};

const C_SHARP: Rules = Rules {
    bracketed: &[
        "block",
        "declaration_list",
        "enum_member_declaration_list",
        "accessor_list",
        "switch_body",
        "initializer_expression",
        "argument_list",
        "parameter_list",
    ],
    spans: &["raw_string_literal", "verbatim_string_literal"],
    comments: &["comment", "documentation_comment"],
    imports: &["using_directive"],
    ..NONE
};

const SWIFT: Rules = Rules {
    bracketed: &[
        "class_body",
        "enum_class_body",
        "protocol_body",
        "function_body",
        "computed_property",
        "lambda_literal",
        "switch_statement",
        "if_statement",
        "guard_statement",
        "for_statement",
        "while_statement",
        "do_statement",
        "array_literal",
        "dictionary_literal",
        "value_arguments",
    ],
    spans: &["multiline_comment", "multi_line_string_literal"],
    imports: &["import_declaration"],
    ..NONE
};

const JAVA: Rules = Rules {
    bracketed: &[
        "block",
        "class_body",
        "interface_body",
        "enum_body",
        "annotation_type_body",
        "constructor_body",
        "module_body",
        "switch_block",
        "array_initializer",
        "argument_list",
        "formal_parameters",
    ],
    spans: &["block_comment", "string_literal"],
    comments: &["line_comment"],
    imports: &["import_declaration"],
    ..NONE
};

const PHP: Rules = Rules {
    bracketed: &[
        "declaration_list",
        "enum_declaration_list",
        "compound_statement",
        "match_block",
        "switch_block",
        "property_hook_list",
        "array_creation_expression",
        "arguments",
        "formal_parameters",
        "namespace_use_group",
    ],
    spans: &["heredoc", "nowdoc"],
    imports: &["namespace_use_declaration"],
    ..NONE
};

const RUBY: Rules = Rules {
    bracketed: &[
        "method",
        "singleton_method",
        "class",
        "singleton_class",
        "module",
        "do_block",
        "do",
        "block",
        "if",
        "unless",
        "case",
        "case_match",
        "begin",
        "hash",
        "array",
        "argument_list",
    ],
    spans: &["heredoc_body"],
    ..NONE
};

const LUA: Rules = Rules {
    bracketed: &[
        "function_declaration",
        "function_definition",
        "do_statement",
        "while_statement",
        "for_statement",
        "if_statement",
        "table_constructor",
        "arguments",
        "parameters",
    ],
    spans: &["string"],
    ..NONE
};

const SHELL: Rules = Rules {
    bracketed: &[
        "compound_statement",
        "subshell",
        "do_group",
        "if_statement",
        "case_statement",
        "array",
    ],
    spans: &["heredoc_body"],
    ..NONE
};

const STYLE_SHEET: Rules = Rules {
    bracketed: &["block", "keyframe_block_list"],
    comments: &["comment", "js_comment"],
    imports: &["import_statement", "use_statement", "forward_statement"],
    ..NONE
};

const HTML: Rules = Rules {
    bracketed: &["element", "script_element", "style_element"],
    ..NONE
};

const MARKDOWN: Rules = Rules {
    spans: &[
        "fenced_code_block",
        "minus_metadata",
        "plus_metadata",
        "html_block",
        "pipe_table",
        "list_item",
        "block_quote",
    ],
    comments: &[],
    headed: &["section"],
    ..NONE
};

const TOML: Rules = Rules {
    bracketed: &["array", "inline_table"],
    spans: &["table", "table_array_element", "string"],
    ..NONE
};

const YAML: Rules = Rules {
    bracketed: &["flow_mapping", "flow_sequence"],
    spans: &["block_mapping_pair", "block_sequence_item"],
    ..NONE
};

impl Grammar {
    pub(crate) fn rules(self) -> &'static Rules {
        match self {
            Grammar::Rust => &RUST,
            Grammar::Go => &GO,
            Grammar::TypeScript | Grammar::Tsx | Grammar::JavaScript => &SCRIPT,
            Grammar::Python => &PYTHON,
            Grammar::Json => &JSON,
            Grammar::C => &C,
            Grammar::Cpp => &CPP,
            Grammar::ObjectiveC => &OBJECTIVE_C,
            Grammar::CSharp => &C_SHARP,
            Grammar::Swift => &SWIFT,
            Grammar::Java => &JAVA,
            Grammar::Php => &PHP,
            Grammar::Ruby => &RUBY,
            Grammar::Lua => &LUA,
            Grammar::Shell => &SHELL,
            Grammar::Css | Grammar::Scss => &STYLE_SHEET,
            Grammar::Html => &HTML,
            Grammar::Markdown => &MARKDOWN,
            Grammar::MarkdownInline => &NONE,
            Grammar::Toml => &TOML,
            Grammar::Yaml => &YAML,
        }
    }
}

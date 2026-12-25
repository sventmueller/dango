//! The languages Tree-sitter parses here, which of them a document or a piece embedded in another is written in, and
//! the kinds of their nodes that fold.

mod rules;

use std::path::Path;

use ide_document::Text;
use ide_document::syntax::Language;

pub(crate) use rules::Rules;

/// A language with a Tree-sitter grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grammar {
    Rust,
    Go,
    /// TypeScript without JSX.
    TypeScript,
    /// TypeScript with JSX.
    Tsx,
    /// JavaScript, with JSX.
    JavaScript,
    Python,
    Json,
    C,
    Cpp,
    /// Objective-C, which also stands in for Objective-C++.
    ObjectiveC,
    CSharp,
    Swift,
    Java,
    Php,
    Ruby,
    Lua,
    /// Bash and the shells close to it.
    Shell,
    Css,
    Scss,
    Html,
    /// Markdown's blocks.
    Markdown,
    /// The text within Markdown's blocks, which only occurs embedded.
    MarkdownInline,
    Toml,
    Yaml,
}

/// How many lines of a header tell C, C++ and Objective-C apart.
const HEADER_LINES: usize = 400;
/// How many characters of each of those lines are read.
const HEADER_COLUMNS: usize = 32;

/// What a line of a header begins with only in Objective-C.
const OBJECTIVE_C_STARTS: [&str; 5] = ["@interface", "@protocol", "@class", "@import", "#import"];
/// What a line of a header begins with only in C++; `extern "C"` guards headers of C as well and says nothing.
const CPP_STARTS: [&str; 7] = [
    "class ",
    "namespace ",
    "template",
    "using ",
    "public:",
    "private:",
    "protected:",
];

impl Grammar {
    pub(crate) const ALL: [Grammar; 24] = [
        Grammar::Rust,
        Grammar::Go,
        Grammar::TypeScript,
        Grammar::Tsx,
        Grammar::JavaScript,
        Grammar::Python,
        Grammar::Json,
        Grammar::C,
        Grammar::Cpp,
        Grammar::ObjectiveC,
        Grammar::CSharp,
        Grammar::Swift,
        Grammar::Java,
        Grammar::Php,
        Grammar::Ruby,
        Grammar::Lua,
        Grammar::Shell,
        Grammar::Css,
        Grammar::Scss,
        Grammar::Html,
        Grammar::Markdown,
        Grammar::MarkdownInline,
        Grammar::Toml,
        Grammar::Yaml,
    ];

    /// The grammar of the document `text`, coloured as `language`, whose file is `path`; `None` for a language without
    /// one, and for the formats the lexer only colours like a relative of theirs: Less as CSS, XML and Vue as HTML.
    pub fn of(language: Option<Language>, path: Option<&Path>, text: &Text) -> Option<Grammar> {
        let extension = path
            .and_then(Path::extension)
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        let extension = extension.as_deref();
        let Some(language) = language else {
            return match extension? {
                "lua" => Some(Grammar::Lua),
                "m" | "mm" => Some(Grammar::ObjectiveC),
                _ => None,
            };
        };
        Some(match language.name() {
            "rust" => Grammar::Rust,
            "go" => Grammar::Go,
            "typescript" if extension == Some("tsx") => Grammar::Tsx,
            "typescript" => Grammar::TypeScript,
            "javascript" => Grammar::JavaScript,
            "python" => Grammar::Python,
            "json" => Grammar::Json,
            "c" if extension == Some("h") => header(text),
            "c" => Grammar::C,
            "cpp" => Grammar::Cpp,
            "csharp" => Grammar::CSharp,
            "swift" => Grammar::Swift,
            "java" => Grammar::Java,
            "php" => Grammar::Php,
            "ruby" => Grammar::Ruby,
            "bash" => Grammar::Shell,
            "css" if extension == Some("scss") => Grammar::Scss,
            "css" if extension != Some("less") => Grammar::Css,
            "html" if matches!(extension, None | Some("html" | "htm" | "xhtml")) => Grammar::Html,
            "markdown" => Grammar::Markdown,
            "toml" => Grammar::Toml,
            "yaml" => Grammar::Yaml,
            _ => return None,
        })
    }

    /// The grammar of a piece that the document around it says is written in `name`, such as a code fence.
    pub(crate) fn named(name: &str) -> Option<Grammar> {
        let end = name
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '-' | '_')))
            .unwrap_or(name.len());
        Some(match name[..end].to_ascii_lowercase().as_str() {
            "rust" | "rs" => Grammar::Rust,
            "go" | "golang" => Grammar::Go,
            "typescript" | "ts" | "mts" | "cts" => Grammar::TypeScript,
            "tsx" => Grammar::Tsx,
            "javascript" | "js" | "jsx" | "mjs" | "cjs" => Grammar::JavaScript,
            "python" | "py" | "python3" => Grammar::Python,
            "json" | "jsonc" | "json5" => Grammar::Json,
            "c" | "h" => Grammar::C,
            "cpp" | "c++" | "cc" | "cxx" | "hpp" => Grammar::Cpp,
            "objc" | "objective-c" | "objectivec" | "obj-c" => Grammar::ObjectiveC,
            "csharp" | "c#" | "cs" => Grammar::CSharp,
            "swift" => Grammar::Swift,
            "java" => Grammar::Java,
            "php" => Grammar::Php,
            "ruby" | "rb" => Grammar::Ruby,
            "lua" => Grammar::Lua,
            "bash" | "sh" | "shell" | "zsh" => Grammar::Shell,
            "css" => Grammar::Css,
            "scss" => Grammar::Scss,
            "html" => Grammar::Html,
            "markdown" | "md" => Grammar::Markdown,
            "markdown_inline" => Grammar::MarkdownInline,
            "toml" => Grammar::Toml,
            "yaml" | "yml" => Grammar::Yaml,
            _ => return None,
        })
    }

    pub(crate) fn language(self) -> tree_sitter::Language {
        match self {
            Grammar::Rust => tree_sitter_rust::LANGUAGE.into(),
            Grammar::Go => tree_sitter_go::LANGUAGE.into(),
            Grammar::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Grammar::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Grammar::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Grammar::Python => tree_sitter_python::LANGUAGE.into(),
            Grammar::Json => tree_sitter_json::LANGUAGE.into(),
            Grammar::C => tree_sitter_c::LANGUAGE.into(),
            Grammar::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Grammar::ObjectiveC => tree_sitter_objc::LANGUAGE.into(),
            Grammar::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Grammar::Swift => tree_sitter_swift::LANGUAGE.into(),
            Grammar::Java => tree_sitter_java::LANGUAGE.into(),
            Grammar::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Grammar::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Grammar::Lua => tree_sitter_lua::LANGUAGE.into(),
            Grammar::Shell => tree_sitter_bash::LANGUAGE.into(),
            Grammar::Css => tree_sitter_css::LANGUAGE.into(),
            Grammar::Scss => tree_sitter_scss::language(),
            Grammar::Html => tree_sitter_html::LANGUAGE.into(),
            Grammar::Markdown => tree_sitter_md::LANGUAGE.into(),
            Grammar::MarkdownInline => tree_sitter_md::INLINE_LANGUAGE.into(),
            Grammar::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
            Grammar::Yaml => tree_sitter_yaml::LANGUAGE.into(),
        }
    }
}

/// The language of the header `text`, which its extension `h` leaves open.
fn header(text: &Text) -> Grammar {
    for line in 0..text.line_count().min(HEADER_LINES) {
        let Some(head) = text.line_head(line, HEADER_COLUMNS) else {
            break;
        };
        let head = head.trim_start();
        if OBJECTIVE_C_STARTS.iter().any(|start| head.starts_with(start)) {
            return Grammar::ObjectiveC;
        }
        if CPP_STARTS.iter().any(|start| head.starts_with(start)) {
            return Grammar::Cpp;
        }
    }
    Grammar::C
}

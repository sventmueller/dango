//! What the servers answered, as an agent reads it.

use std::path::Path;

use ide_agent_core::diagnostics::{self, Severity};
use ide_agent_core::language::{Entry, LanguageError};
use lsp_types::{Diagnostic, DiagnosticSeverity, DocumentSymbol, NumberOrString, Range, SymbolKind};

use super::failed;
use crate::{Error, Hover};

/// `found`, which a server published for the file `path`.
pub fn diagnostic(path: &Path, found: &Diagnostic) -> diagnostics::Diagnostic {
    let code = match &found.code {
        Some(NumberOrString::String(code)) => format!(" [{code}]"),
        Some(NumberOrString::Number(code)) => format!(" [{code}]"),
        None => String::new(),
    };
    diagnostics::Diagnostic {
        path: path.to_path_buf(),
        line: found.range.start.line.saturating_add(1),
        column: found.range.start.character.saturating_add(1),
        severity: match found.severity {
            Some(DiagnosticSeverity::WARNING) => Severity::Warning,
            Some(DiagnosticSeverity::INFORMATION) => Severity::Info,
            Some(DiagnosticSeverity::HINT) => Severity::Hint,
            _ => Severity::Error,
        },
        message: format!("{}{code}", found.message),
        source: found.source.clone(),
    }
}

/// What a server said about a symbol, with its place among the servers asked.
pub type Said = (usize, Result<Option<Hover>, Error>);

/// The texts of `answers`, the main server's first; an error only where no server answered at all.
pub fn hover(mut answers: Vec<Said>) -> Result<Option<String>, LanguageError> {
    answers.sort_by_key(|(at, _)| *at);
    let (mut texts, mut first_error, mut answered) = (Vec::new(), None, false);
    for (_, answer) in answers {
        match answer {
            Ok(hover) => {
                answered = true;
                let text = hover.map(|hover| hover.markdown.trim().to_string()).unwrap_or_default();
                if !text.is_empty() && !texts.contains(&text) {
                    texts.push(text);
                }
            }
            Err(error) => first_error = first_error.or(Some(error)),
        }
    }
    match first_error {
        Some(error) if !answered => Err(failed(&error)),
        _ => Ok((!texts.is_empty()).then(|| texts.join("\n\n---\n\n"))),
    }
}

/// `symbols`, those of one file, each before those it contains.
pub fn outline(symbols: Vec<DocumentSymbol>) -> Vec<Entry> {
    let mut entries = Vec::new();
    nested(symbols, 0, &mut entries);
    entries
}

/// Adds `symbols`, which `depth` others contain, to `entries`, each before those it contains.
fn nested(symbols: Vec<DocumentSymbol>, depth: usize, entries: &mut Vec<Entry>) {
    for symbol in symbols {
        entries.push(Entry {
            name: symbol.name,
            kind: kind_name(symbol.kind).to_string(),
            detail: symbol.detail.filter(|detail| !detail.trim().is_empty()),
            lines: lines(symbol.range),
            depth,
        });
        nested(symbol.children.unwrap_or_default(), depth + 1, entries);
    }
}

/// The first and last line `range` has text on, counted from 1.
fn lines(range: Range) -> (u32, u32) {
    let (first, last) = (range.start.line, range.end.line);
    let last = if range.end.character == 0 && last > first {
        last - 1
    } else {
        last
    };
    (first.saturating_add(1), last.saturating_add(1))
}

/// `kind` in lowercase words.
pub fn kind_name(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::FILE => "file",
        SymbolKind::MODULE => "module",
        SymbolKind::NAMESPACE => "namespace",
        SymbolKind::PACKAGE => "package",
        SymbolKind::CLASS => "class",
        SymbolKind::METHOD => "method",
        SymbolKind::PROPERTY => "property",
        SymbolKind::FIELD => "field",
        SymbolKind::CONSTRUCTOR => "constructor",
        SymbolKind::ENUM => "enum",
        SymbolKind::INTERFACE => "interface",
        SymbolKind::FUNCTION => "function",
        SymbolKind::VARIABLE => "variable",
        SymbolKind::CONSTANT => "constant",
        SymbolKind::STRUCT => "struct",
        SymbolKind::ENUM_MEMBER => "enum member",
        SymbolKind::EVENT => "event",
        SymbolKind::OPERATOR => "operator",
        SymbolKind::TYPE_PARAMETER => "type parameter",
        SymbolKind::STRING => "string",
        SymbolKind::NUMBER => "number",
        SymbolKind::BOOLEAN => "boolean",
        SymbolKind::ARRAY => "array",
        SymbolKind::OBJECT => "object",
        SymbolKind::KEY => "key",
        SymbolKind::NULL => "null",
        _ => "symbol",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_outline_nests_and_ends_on_the_last_line_with_text() {
        let range = |from: u32, to: u32, character: u32| json!({"start": {"line": from, "character": 0}, "end": {"line": to, "character": character}});
        let symbols: Vec<DocumentSymbol> = serde_json::from_value(json!([
            {"name": "Order", "kind": 23, "range": range(0, 4, 0), "selectionRange": range(0, 0, 5), "children": [
                {"name": "total", "detail": "u32", "kind": 8, "range": range(1, 1, 9), "selectionRange": range(1, 1, 5)},
            ]},
            {"name": "main", "detail": " ", "kind": 12, "range": range(5, 6, 1), "selectionRange": range(5, 5, 4)},
        ]))
        .unwrap();
        let entries = outline(symbols);
        let told: Vec<_> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.kind.as_str(), e.detail.as_deref(), e.lines, e.depth))
            .collect();
        assert_eq!(
            told,
            [
                ("Order", "struct", None, (1, 4), 0),
                ("total", "field", Some("u32"), (2, 2), 1),
                ("main", "function", None, (6, 7), 0),
            ]
        );
    }

    #[test]
    fn what_several_servers_say_comes_once_with_the_main_one_first() {
        let said = |text: &str| {
            Ok(Some(Hover {
                markdown: text.into(),
                range: None,
            }))
        };
        assert_eq!(
            hover(vec![(2, said("fn a()")), (1, said("a lint")), (0, said(" fn a()\n"))]),
            Ok(Some("fn a()\n\n---\n\na lint".into()))
        );
        let silent = || Err(Error::Unsupported("textDocument/hover"));
        assert_eq!(
            hover(vec![(0, Ok(None)), (1, silent())]),
            Ok(None),
            "one had nothing to say"
        );
        assert!(hover(vec![(0, silent())]).is_err(), "none answers hovers");
    }
}

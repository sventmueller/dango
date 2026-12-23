//! Problems that tools other than language servers report, such as a failed command in the terminal (E349), shown in
//! an editor beside the servers' own diagnostics.

use crate::decorate;
use crate::editor::Editor;

/// A problem a tool other than a language server reported at a line and perhaps a column, both from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    pub line: u32,
    pub column: Option<u32>,
    pub warning: bool,
    pub message: String,
}

/// Shows `reported` in `view` from `source`, labelled `label`, beside the servers' own diagnostics, in place of what
/// `source` showed before: from its column to the end of the word there, or its whole line without a column. The
/// terminal marks the problems a failed command printed this way (E349).
pub fn show_reported(view: &dyn Editor, source: u64, label: &str, reported: &[Reported]) {
    use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
    let diagnostics: Vec<Diagnostic> = {
        let document = view.document();
        let text = document.text();
        reported
            .iter()
            .map(|problem| {
                let line = problem.line.saturating_sub(1);
                let (start, end) = match problem.column {
                    Some(column) => {
                        let shown = text.line(usize::try_from(line).unwrap_or(usize::MAX));
                        word_span(shown.as_deref().unwrap_or_default(), column.saturating_sub(1))
                    }
                    None => (0, u32::MAX),
                };
                Diagnostic {
                    range: Range::new(Position::new(line, start), Position::new(line, end)),
                    severity: Some(if problem.warning {
                        DiagnosticSeverity::WARNING
                    } else {
                        DiagnosticSeverity::ERROR
                    }),
                    source: Some(label.into()),
                    message: problem.message.clone(),
                    ..Diagnostic::default()
                }
            })
            .collect()
    };
    decorate::set_diagnostics_from(view, source, &diagnostics);
}

/// The UTF-16 columns of the word that starts at character `column` of `line`, at least one character wide.
fn word_span(line: &str, column: u32) -> (u32, u32) {
    let chars: Vec<char> = line.trim_end_matches(['\n', '\r']).chars().collect();
    let at = usize::try_from(column).unwrap_or(usize::MAX).min(chars.len());
    let word = chars[at..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || **c == '_')
        .count()
        .max(1);
    let utf16 = |chars: &[char]| chars.iter().map(|c| c.len_utf16()).sum::<usize>();
    let start = utf16(&chars[..at]);
    let end = start + utf16(&chars[at..(at + word).min(chars.len())]).max(1);
    let wide = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    (wide(start), wide(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reported_column_marks_the_word_there() {
        assert_eq!(word_span("    let value = 1;\n", 8), (8, 13));
        assert_eq!(word_span("a(b)", 1), (1, 2), "a mark one character wide at least");
        assert_eq!(
            word_span("ä😀x_y z", 2),
            (3, 6),
            "columns count characters, ranges UTF-16"
        );
        assert_eq!(word_span("short", 40), (5, 6), "past the end of the line");
    }
}

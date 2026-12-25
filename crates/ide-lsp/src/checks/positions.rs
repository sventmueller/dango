//! From the lines and columns a checker names to the protocol's diagnostics.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString, Position, Range};

use super::Linter;
use super::parse::{Finding, Severity, Unit};

/// The most bytes of a file that are read for the columns of its findings; further down they mark whole lines.
const TEXT: u64 = 8 * 1024 * 1024;

/// Where a run took place, by its real path, and the folder as the app names it.
pub(super) struct Roots<'a> {
    pub(super) real_dir: &'a Path,
    pub(super) real_root: &'a Path,
    pub(super) root: &'a Path,
    /// The file a finding about the whole project is shown in.
    pub(super) config: &'a Path,
}

impl Roots<'_> {
    /// The path the app knows the file `said` by; `None` for one outside the project.
    fn named(&self, said: &str) -> Option<PathBuf> {
        let mut path = PathBuf::new();
        for part in self.real_dir.join(said).components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    path.pop();
                }
                part => path.push(part),
            }
        }
        let inside = path
            .strip_prefix(self.real_root)
            .or_else(|_| path.strip_prefix(self.root));
        inside.ok().map(|inside| self.root.join(inside))
    }
}

/// `findings` of `linter` as diagnostics by the file they are in.
pub(super) fn diagnostics(linter: Linter, findings: Vec<Finding>, roots: &Roots) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
    let mut by_file: BTreeMap<PathBuf, Vec<Finding>> = BTreeMap::new();
    for finding in findings {
        let file = match &finding.file {
            Some(said) => roots.named(said),
            None => Some(roots.config.to_path_buf()),
        };
        if let Some(file) = file {
            by_file.entry(file).or_default().push(finding);
        }
    }
    by_file
        .into_iter()
        .map(|(file, findings)| {
            let text = start_of(&file);
            let lines: Vec<&str> = text.lines().collect();
            let shown = findings
                .into_iter()
                .map(|finding| diagnostic(linter, finding, &lines))
                .collect();
            (file, shown)
        })
        .collect()
}

fn start_of(file: &Path) -> String {
    let mut bytes = Vec::new();
    // What cannot be read has no lines, and its findings mark whole ones.
    if let Err(error) = File::open(file).and_then(|file| file.take(TEXT).read_to_end(&mut bytes)) {
        ide_core::diag::report("reading a checked file", error);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn diagnostic(linter: Linter, finding: Finding, lines: &[&str]) -> Diagnostic {
    let line = finding.line.saturating_sub(1);
    let text = |line: u32| usize::try_from(line).ok().and_then(|line| lines.get(line)).copied();
    let column =
        |line: u32, column: u32| utf16(text(line).unwrap_or_default(), column.saturating_sub(1), linter.unit());
    let (start, end) = match finding.column {
        None => {
            let shown = text(line).unwrap_or_default();
            let indent = shown.len() - shown.trim_start().len();
            let end = match text(line) {
                Some(shown) => units(shown.trim_end()),
                None => u32::MAX,
            };
            (
                Position::new(line, units(&shown[..indent]).min(end)),
                Position::new(line, end),
            )
        }
        Some(at) => {
            let start = Position::new(line, column(line, at));
            let given = finding.end.map(|(end_line, end_column)| {
                let end_line = end_line.saturating_sub(1);
                Position::new(end_line, column(end_line, end_column))
            });
            let end = given
                .filter(|end| *end > start)
                .unwrap_or_else(|| Position::new(line, word_end(text(line).unwrap_or_default(), start.character)));
            (start, end)
        }
    };
    Diagnostic {
        range: Range::new(start, end),
        severity: Some(match finding.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
        }),
        code: finding.rule.map(NumberOrString::String),
        source: Some(linter.name().to_string()),
        message: finding.message,
        ..Diagnostic::default()
    }
}

fn units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// The UTF-16 column of `column`, counted from 0 in `unit`, in `line`, at most its end.
fn utf16(line: &str, column: u32, unit: Unit) -> u32 {
    match unit {
        Unit::Utf16 => column.min(units(line)),
        Unit::Bytes => {
            let mut at = usize::try_from(column).unwrap_or(usize::MAX).min(line.len());
            while !line.is_char_boundary(at) {
                at -= 1;
            }
            units(&line[..at])
        }
    }
}

/// The UTF-16 column behind the word that starts at column `start` of `line`, one further at least.
fn word_end(line: &str, start: u32) -> u32 {
    let mut at = 0;
    let mut end = start;
    for c in line.chars() {
        let width = u32::try_from(c.len_utf16()).unwrap_or(1);
        if at >= start {
            if !(c.is_alphanumeric() || c == '_') {
                break;
            }
            end = at + width;
        }
        at += width;
    }
    end.max(start.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(file: Option<&str>, line: u32, column: Option<u32>) -> Finding {
        Finding {
            file: file.map(str::to_string),
            line,
            column,
            end: None,
            severity: Severity::Warning,
            rule: Some("rule".into()),
            message: "text".into(),
        }
    }

    fn ranges(linter: Linter, text: &str, findings: Vec<Finding>) -> Vec<(u32, u32)> {
        let dir = ide_core::testing::scratch("checks-positions");
        std::fs::write(dir.join("a"), text).unwrap();
        let roots = Roots {
            real_dir: &dir,
            real_root: &dir,
            root: &dir,
            config: &dir.join("config"),
        };
        let found = diagnostics(linter, findings, &roots);
        found[&dir.join("a")]
            .iter()
            .map(|d| (d.range.start.character, d.range.end.character))
            .collect()
    }

    #[test]
    fn a_column_marks_its_word_in_utf16_whatever_the_checker_counts() {
        let text = "ä😀 := value1 + 2\n";
        let at_value = u32::try_from(text.find("value1").unwrap()).unwrap() + 1;
        assert_eq!(
            ranges(Linter::GolangciLint, text, vec![finding(Some("a"), 1, Some(at_value))]),
            [(7, 13)],
            "bytes"
        );
        assert_eq!(
            ranges(Linter::SwiftLint, text, vec![finding(Some("a"), 1, Some(8))]),
            [(7, 13)]
        );
        let ended = Finding {
            end: Some((1, 6)),
            ..finding(Some("a"), 1, Some(1))
        };
        assert_eq!(ranges(Linter::Stylelint, text, vec![ended]), [(0, 5)]);
    }

    #[test]
    fn without_a_column_the_text_of_the_line_is_marked_and_beyond_the_file_nothing_breaks() {
        let found = vec![
            finding(Some("a"), 1, None),
            finding(Some("a"), 9, Some(4)),
            finding(Some("a"), 0, Some(0)),
        ];
        assert_eq!(
            ranges(Linter::PhpStan, "  $x = 1;  \n", found),
            [(2, 9), (0, 1), (0, 1)]
        );
    }

    #[test]
    fn files_are_named_as_the_app_names_them_and_none_outside_the_project() {
        let roots = Roots {
            real_dir: Path::new("/private/p/svc"),
            real_root: Path::new("/private/p"),
            root: Path::new("/p"),
            config: Path::new("/p/phpstan.neon"),
        };
        assert_eq!(roots.named("./main.go"), Some(PathBuf::from("/p/svc/main.go")));
        assert_eq!(roots.named("/private/p/a.php"), Some(PathBuf::from("/p/a.php")));
        assert_eq!(roots.named("../../etc/passwd"), None);
        let found = diagnostics(Linter::PhpStan, vec![finding(None, 1, None)], &roots);
        assert!(found.contains_key(Path::new("/p/phpstan.neon")));
    }
}

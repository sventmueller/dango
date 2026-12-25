//! What each checker prints, read into findings as it names them: files, lines and columns from 1.

use std::collections::BTreeMap;

use ide_core::explain::Explained;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use splat_i18n::tf;

use super::Linter;

/// The most findings of one run that are kept.
const MOST: usize = 5000;

/// The most characters of a finding's message that are kept.
const LONGEST: usize = 2000;

/// How many places of an output are tried as the start of its JSON, which warnings may precede.
const STARTS: usize = 64;

/// How a checker counts columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unit {
    Utf16,
    Bytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Severity {
    Error,
    Warning,
}

/// A finding as the checker names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Finding {
    /// The file, absolute or below the folder the checker ran in; `None` for one about the whole project.
    pub(super) file: Option<String>,
    pub(super) line: u32,
    pub(super) column: Option<u32>,
    /// The line and column just behind it.
    pub(super) end: Option<(u32, u32)>,
    pub(super) severity: Severity,
    pub(super) rule: Option<String>,
    pub(super) message: String,
}

/// What a run printed.
pub(super) struct Printed<'a> {
    pub(super) code: Option<i32>,
    pub(super) stdout: &'a str,
    pub(super) stderr: &'a str,
    /// Whether the start of `stderr` was dropped.
    pub(super) cut: bool,
}

impl Linter {
    pub(super) fn unit(self) -> Unit {
        match self {
            Linter::GolangciLint => Unit::Bytes,
            _ => Unit::Utf16,
        }
    }

    /// The findings `printed` holds, or why the run failed: an exit code that stands for a failure, or output that says
    /// there are findings and names none.
    pub(super) fn read(self, printed: &Printed) -> Result<Vec<Finding>, Explained> {
        let (clean, found): (&[i32], &[i32]) = match self {
            Linter::SwiftLint => (&[0], &[2]),
            Linter::GolangciLint => (&[0], &[1]),
            Linter::PhpStan | Linter::Markdownlint => (&[0], &[1]),
            Linter::Stylelint => (&[0], &[2]),
        };
        if self == Linter::SwiftLint && printed.stderr.contains("No lintable files found") {
            return Ok(Vec::new());
        }
        let findings = match printed.code {
            // The module has no Go files.
            Some(5) if self == Linter::GolangciLint => Vec::new(),
            Some(code) if clean.contains(&code) => {
                self.findings(printed).ok_or_else(|| Explained(self.reason(printed)))?
            }
            Some(code) if found.contains(&code) => {
                let findings = self.findings(printed).unwrap_or_default();
                if findings.is_empty() {
                    return Err(Explained(self.reason(printed)));
                }
                findings
            }
            _ => return Err(Explained(self.reason(printed))),
        };
        Ok(findings.into_iter().take(MOST).map(shortened).collect())
    }

    fn findings(self, printed: &Printed) -> Option<Vec<Finding>> {
        match self {
            Linter::SwiftLint => json(printed).map(swiftlint),
            Linter::PhpStan => json(printed).map(phpstan),
            Linter::GolangciLint => json(printed).map(golangci),
            Linter::Stylelint => json(printed).map(stylelint),
            Linter::Markdownlint => match json::<Vec<MarkdownFinding>>(printed) {
                Some(findings) => Some(findings.into_iter().map(markdownlint).collect()),
                None if printed.cut => None,
                None => Some(printed.stderr.lines().filter_map(markdownlint_line).collect()),
            },
        }
    }

    /// Why the run failed, in the checker's own words.
    fn reason(self, printed: &Printed) -> String {
        let report = (self == Linter::GolangciLint)
            .then(|| json::<Golangci>(printed)?.report?.error)
            .flatten();
        if let Some(error) = report.filter(|error| !error.trim().is_empty()) {
            return cut(error.trim(), 300);
        }
        let said = |text: &str| {
            let lines: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with("Note:") && !line.contains("level=warning"))
                .take(2)
                .collect();
            (!lines.is_empty()).then(|| cut(&lines.join(" "), 300))
        };
        said(printed.stderr)
            .or_else(|| said(printed.stdout))
            .unwrap_or_else(|| tf("{} hat keine lesbare Antwort gegeben", &[self.name()]))
    }
}

/// The first `most` characters of `text`, with an ellipsis in place of the rest.
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

fn shortened(finding: Finding) -> Finding {
    Finding {
        message: cut(&finding.message, LONGEST),
        rule: finding.rule.map(|rule| cut(&rule, 200)),
        ..finding
    }
}

/// The JSON of `printed`: on standard output, else on standard error, behind lines of another kind.
fn json<T: DeserializeOwned>(printed: &Printed) -> Option<T> {
    let within = |text: &str| {
        let mut at = 0;
        text.split_inclusive('\n')
            .map(|line| {
                let start = at;
                at += line.len();
                (start, line)
            })
            .filter(|(_, line)| line.starts_with(['[', '{']))
            .take(STARTS)
            .find_map(|(start, _)| {
                serde_json::Deserializer::from_str(&text[start..])
                    .into_iter::<T>()
                    .next()?
                    .ok()
            })
    };
    within(printed.stdout).or_else(|| within(printed.stderr))
}

#[derive(Deserialize)]
struct SwiftFinding {
    file: Option<String>,
    line: Option<u32>,
    character: Option<u32>,
    reason: String,
    rule_id: Option<String>,
    severity: Option<String>,
}

fn swiftlint(findings: Vec<SwiftFinding>) -> Vec<Finding> {
    findings
        .into_iter()
        .map(|found| Finding {
            file: found.file,
            line: found.line.unwrap_or(1),
            column: found.character,
            end: None,
            severity: severity(found.severity.as_deref()),
            rule: found.rule_id,
            message: found.reason,
        })
        .collect()
}

fn severity(word: Option<&str>) -> Severity {
    match word {
        Some(word) if word.eq_ignore_ascii_case("error") => Severity::Error,
        _ => Severity::Warning,
    }
}

#[derive(Deserialize)]
struct PhpStan {
    /// An object by path, or an empty array without any, as PHP writes it.
    files: serde_json::Value,
    #[serde(default)]
    errors: Vec<String>,
}

#[derive(Deserialize)]
struct PhpFile {
    messages: Vec<PhpMessage>,
}

#[derive(Deserialize)]
struct PhpMessage {
    message: String,
    line: Option<u32>,
    identifier: Option<String>,
}

fn phpstan(answer: PhpStan) -> Vec<Finding> {
    let files: BTreeMap<String, PhpFile> = serde_json::from_value(answer.files).unwrap_or_default();
    let error = |file, line, rule, message| Finding {
        file,
        line,
        column: None,
        end: None,
        severity: Severity::Error,
        rule,
        message,
    };
    let general = answer.errors.into_iter().map(|message| error(None, 1, None, message));
    let in_files = files.into_iter().flat_map(|(path, file)| {
        // A trait's file is named with the class that uses it.
        let path = path.split(" (in context of ").next().unwrap_or(&path).to_string();
        file.messages.into_iter().map(move |found| {
            error(
                Some(path.clone()),
                found.line.unwrap_or(1),
                found.identifier,
                found.message,
            )
        })
    });
    general.chain(in_files).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Golangci {
    issues: Option<Vec<GoIssue>>,
    report: Option<GoReport>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GoReport {
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GoIssue {
    from_linter: String,
    text: String,
    severity: Option<String>,
    pos: GoPosition,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GoPosition {
    filename: String,
    line: u32,
    column: Option<u32>,
}

fn golangci(answer: Golangci) -> Vec<Finding> {
    answer
        .issues
        .unwrap_or_default()
        .into_iter()
        .flat_map(|issue| {
            // An error of the compiler stands in the text, with the positions of its own.
            let compiled: Vec<Finding> = match issue.from_linter.as_str() {
                "typecheck" => issue.text.lines().filter_map(compiler_line).collect(),
                _ => Vec::new(),
            };
            if !compiled.is_empty() {
                return compiled;
            }
            vec![Finding {
                file: Some(issue.pos.filename),
                line: issue.pos.line,
                column: issue.pos.column.filter(|column| *column > 0),
                end: None,
                severity: match issue.from_linter.as_str() {
                    "typecheck" => Severity::Error,
                    _ => severity(issue.severity.as_deref()),
                },
                rule: Some(issue.from_linter),
                message: issue.text,
            }]
        })
        .collect()
}

/// A line such as `./main.go:7:10: declared and not used: b`.
fn compiler_line(line: &str) -> Option<Finding> {
    let (file, at, column, message) = located(line)?;
    Some(Finding {
        file: Some(file.to_string()),
        line: at,
        column,
        end: None,
        severity: Severity::Error,
        rule: Some("typecheck".into()),
        message: message.strip_prefix(':')?.trim().to_string(),
    })
}

/// `line` split into its file, the line, perhaps the column, and what follows them.
fn located(line: &str) -> Option<(&str, u32, Option<u32>, &str)> {
    line.match_indices(':').find_map(|(at, _)| {
        let (number, rest) = number(&line[at + 1..])?;
        let (column, rest) = match rest.strip_prefix(':').and_then(self::number) {
            Some((column, rest)) => (Some(column), rest),
            None => (None, rest),
        };
        (at > 0 && rest.starts_with([' ', ':'])).then_some((&line[..at], number, column, rest))
    })
}

/// The number `text` starts with, and the rest.
fn number(text: &str) -> Option<(u32, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    Some((text[..end].parse().ok()?, &text[end..]))
}

#[derive(Deserialize)]
struct StyledFile {
    source: Option<String>,
    #[serde(default)]
    warnings: Vec<StyleWarning>,
    #[serde(default, rename = "parseErrors")]
    parse_errors: Vec<StyleWarning>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StyleWarning {
    line: Option<u32>,
    column: Option<u32>,
    end_line: Option<u32>,
    end_column: Option<u32>,
    rule: Option<String>,
    severity: Option<String>,
    text: String,
}

fn stylelint(files: Vec<StyledFile>) -> Vec<Finding> {
    files
        .into_iter()
        .flat_map(|file| {
            let source = file.source;
            let all = file.parse_errors.into_iter().chain(file.warnings);
            all.map(|found| {
                // The text names the rule once more at its end.
                let named = found.rule.as_ref().map(|rule| format!(" ({rule})"));
                let message = match named.and_then(|named| found.text.strip_suffix(&named).map(str::to_string)) {
                    Some(text) => text,
                    None => found.text,
                };
                Finding {
                    file: source.clone(),
                    line: found.line.unwrap_or(1),
                    column: found.column,
                    end: found.end_line.zip(found.end_column),
                    severity: severity(found.severity.as_deref()),
                    rule: found.rule,
                    message,
                }
            })
            .collect::<Vec<_>>()
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarkdownFinding {
    file_name: String,
    line_number: u32,
    rule_names: Vec<String>,
    rule_description: String,
    error_detail: Option<String>,
    error_range: Option<(u32, u32)>,
}

// markdownlint calls every finding an error unless told otherwise, and all of them are about style.
fn markdownlint(found: MarkdownFinding) -> Finding {
    Finding {
        file: Some(found.file_name),
        line: found.line_number,
        column: found.error_range.map(|(column, _)| column),
        end: found
            .error_range
            .map(|(column, length)| (found.line_number, column.saturating_add(length))),
        severity: Severity::Warning,
        rule: Some(found.rule_names.join("/")),
        message: match found.error_detail.filter(|detail| !detail.is_empty()) {
            Some(detail) => format!("{} [{detail}]", found.rule_description),
            None => found.rule_description,
        },
    }
}

/// A line of markdownlint-cli2, such as `a.md:3:5 error MD034/no-bare-urls Bare URL used [Context: "…"]`; earlier
/// versions leave out the severity.
fn markdownlint_line(line: &str) -> Option<Finding> {
    let (file, at, column, rest) = located(line)?;
    let rest = rest.strip_prefix(' ')?;
    let rest = ["error ", "warning "]
        .iter()
        .find_map(|word| rest.strip_prefix(word))
        .unwrap_or(rest);
    let (rule, message) = rest.split_once(' ')?;
    Some(Finding {
        file: Some(file.to_string()),
        line: at,
        column,
        end: None,
        severity: Severity::Warning,
        rule: Some(rule.to_string()),
        message: message.to_string(),
    })
}

#[cfg(test)]
mod tests;

//! What the Problems panel lists (E369), without AppKit: the language servers' published diagnostics and the
//! terminals' findings of one folder merged, grouped by file and filtered by severity and source.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ide_agent::{self as published, Diagnostic};

/// The severities the panel's filter tells apart; information and hints go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Error,
    Warning,
    Note,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Error, Level::Warning, Level::Note];

    fn of(severity: Severity) -> Level {
        match severity {
            Severity::Error => Level::Error,
            Severity::Warning => Level::Warning,
            Severity::Info | Severity::Hint => Level::Note,
        }
    }
}

/// How serious a problem is, as its reporter says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

impl From<published::Severity> for Severity {
    fn from(severity: published::Severity) -> Severity {
        match severity {
            published::Severity::Error => Severity::Error,
            published::Severity::Warning => Severity::Warning,
            published::Severity::Info => Severity::Info,
            published::Severity::Hint => Severity::Hint,
        }
    }
}

/// Who reports a problem.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// A language server, by the source it names, such as `rustc` or `eslint`; empty when it names none.
    Server(String),
    /// A command that failed in a terminal (E349).
    Terminal,
}

/// One problem in a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Problem {
    /// The line, counted from 1.
    pub line: u32,
    /// The column in UTF-16 code units, counted from 1, if it is known.
    pub column: Option<u32>,
    pub severity: Severity,
    pub message: String,
    pub source: Source,
}

impl Problem {
    pub fn level(&self) -> Level {
        Level::of(self.severity)
    }
}

/// The problems of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub path: PathBuf,
    /// The path as the panel names it: below the folder when it is there.
    pub relative: String,
    /// By line, then column.
    pub problems: Vec<Problem>,
}

/// Which problems show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub levels: BTreeSet<Level>,
    /// Only this source's; every source's when `None`.
    pub source: Option<Source>,
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            levels: Level::ALL.into_iter().collect(),
            source: None,
        }
    }
}

impl Filter {
    fn passes_source(&self, problem: &Problem) -> bool {
        self.source.as_ref().is_none_or(|source| *source == problem.source)
    }

    fn passes(&self, problem: &Problem) -> bool {
        self.levels.contains(&problem.level()) && self.passes_source(problem)
    }
}

/// A finding of a command that failed in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marked {
    /// Both counted from 1.
    pub line: u32,
    pub column: Option<u32>,
    pub warning: bool,
    pub message: String,
}

/// Every problem of a folder, by file.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Problems {
    /// Sorted by path, each file's problems by line, without duplicates.
    files: Vec<(PathBuf, Vec<Problem>)>,
}

impl Problems {
    /// The servers' `published` diagnostics and the terminals' `marked` findings as one list; a problem two of them
    /// report the same way shows once.
    pub fn merge(published: Vec<Diagnostic>, marked: Vec<(PathBuf, Marked)>) -> Problems {
        let from_servers = published.into_iter().map(|d| {
            let problem = Problem {
                line: d.line,
                column: Some(d.column),
                severity: d.severity.into(),
                message: d.message,
                source: Source::Server(d.source.unwrap_or_default()),
            };
            (d.path, problem)
        });
        let from_terminals = marked.into_iter().map(|(path, mark)| {
            let problem = Problem {
                line: mark.line,
                column: mark.column,
                severity: if mark.warning {
                    Severity::Warning
                } else {
                    Severity::Error
                },
                message: mark.message,
                source: Source::Terminal,
            };
            (path, problem)
        });
        let all: BTreeSet<(PathBuf, Problem)> = from_servers.chain(from_terminals).collect();
        let mut files: Vec<(PathBuf, Vec<Problem>)> = Vec::new();
        for (path, problem) in all {
            match files.last_mut() {
                Some((last, problems)) if *last == path => problems.push(problem),
                _ => files.push((path, vec![problem])),
            }
        }
        Problems { files }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// How many problems of each level `filter`'s source lets through, in the order of [`Level::ALL`].
    pub fn counts(&self, filter: &Filter) -> [usize; 3] {
        let mut counts = [0; 3];
        for problem in self.files.iter().flat_map(|(_, problems)| problems) {
            if filter.passes_source(problem) {
                counts[problem.level() as usize] += 1;
            }
        }
        counts
    }

    /// The sources that report anything, servers by name first, then the terminals.
    pub fn sources(&self) -> Vec<Source> {
        let sources: BTreeSet<Source> = self
            .files
            .iter()
            .flat_map(|(_, problems)| problems.iter().map(|p| p.source.clone()))
            .collect();
        sources.into_iter().collect()
    }

    /// The files with problems `filter` lets through, named below `root`, one outside it as `outside` names it.
    pub fn groups(&self, root: &Path, filter: &Filter, outside: impl Fn(&Path) -> String) -> Vec<Group> {
        self.files
            .iter()
            .filter_map(|(path, problems)| {
                let shown: Vec<Problem> = problems.iter().filter(|p| filter.passes(p)).cloned().collect();
                (!shown.is_empty()).then(|| Group {
                    path: path.clone(),
                    relative: below(root, path).unwrap_or_else(|| outside(path)),
                    problems: shown,
                })
            })
            .collect()
    }
}

fn below(root: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(root).ok()?;
    (!inside.as_os_str().is_empty()).then(|| inside.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn published(path: &str, line: u32, severity: published::Severity, source: Option<&str>) -> Diagnostic {
        Diagnostic {
            path: PathBuf::from(path),
            line,
            column: 2,
            severity,
            message: format!("{path}:{line}"),
            source: source.map(Into::into),
        }
    }

    fn marked(path: &str, line: u32, warning: bool) -> (PathBuf, Marked) {
        (
            PathBuf::from(path),
            Marked {
                line,
                column: None,
                warning,
                message: format!("{path}:{line}"),
            },
        )
    }

    fn whole(path: &Path) -> String {
        path.display().to_string()
    }

    fn sample() -> Problems {
        Problems::merge(
            vec![
                published("/w/src/b.rs", 9, published::Severity::Error, Some("rustc")),
                published("/w/src/b.rs", 3, published::Severity::Hint, Some("rust-analyzer")),
                published("/w/a.ts", 1, published::Severity::Warning, None),
                published("/w/a.ts", 1, published::Severity::Warning, None),
            ],
            vec![marked("/w/src/b.rs", 5, false), marked("/w/a.ts", 7, true)],
        )
    }

    #[test]
    fn servers_and_terminals_merge_by_file_in_line_order_without_duplicates() {
        let groups = sample().groups(Path::new("/w"), &Filter::default(), whole);
        let names: Vec<&str> = groups.iter().map(|g| g.relative.as_str()).collect();
        assert_eq!(names, ["a.ts", "src/b.rs"]);
        let lines: Vec<u32> = groups[1].problems.iter().map(|p| p.line).collect();
        assert_eq!(lines, [3, 5, 9]);
        assert_eq!(groups[0].problems.len(), 2, "the same warning twice shows once");
        assert_eq!(groups[1].problems[1].source, Source::Terminal);
        assert_eq!(
            Problems::merge(vec![], vec![marked("/elsewhere/c.rs", 1, false)]).groups(
                Path::new("/w"),
                &Filter::default(),
                whole
            )[0]
            .relative,
            "/elsewhere/c.rs"
        );
    }

    #[test]
    fn the_filter_keeps_levels_and_one_source_and_drops_empty_files() {
        let problems = sample();
        let root = Path::new("/w");
        let errors = Filter {
            levels: [Level::Error].into_iter().collect(),
            source: None,
        };
        let groups = problems.groups(root, &errors, whole);
        assert_eq!(groups.len(), 1, "a.ts has no errors");
        assert_eq!(groups[0].problems.len(), 2);
        let terminal = Filter {
            source: Some(Source::Terminal),
            ..Filter::default()
        };
        let total: usize = problems
            .groups(root, &terminal, whole)
            .iter()
            .map(|g| g.problems.len())
            .sum();
        assert_eq!(total, 2);
        assert_eq!(problems.counts(&terminal), [1, 1, 0]);
        assert_eq!(problems.counts(&Filter::default()), [2, 2, 1]);
    }

    #[test]
    fn sources_list_the_servers_by_name_then_the_terminals() {
        assert_eq!(
            sample().sources(),
            [
                Source::Server(String::new()),
                Source::Server("rust-analyzer".into()),
                Source::Server("rustc".into()),
                Source::Terminal
            ]
        );
        assert!(Problems::merge(vec![], vec![]).is_empty());
    }
}

//! Test coverage (E350): the command that runs a tool's tests with coverage, its report written into a scratch folder
//! of the app rather than the project, and the readers of the reports, lcov and Go's coverage profile, which give
//! each file's lines a test ran and the lines none did.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::{Command, Scope, Tool, go};

/// The most lines one block of a Go profile may span; a real block spans a function at most.
const LONGEST_BLOCK: u32 = 5_000;

/// What a report says of one file: the lines, from 1, that a test ran and those that none ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lines {
    covered: BTreeSet<u32>,
    uncovered: BTreeSet<u32>,
}

impl Lines {
    /// Whether a test ran `line`, from 1; `None` for a line the report does not count, such as a comment.
    pub fn at(&self, line: u32) -> Option<bool> {
        if self.covered.contains(&line) {
            Some(true)
        } else if self.uncovered.contains(&line) {
            Some(false)
        } else {
            None
        }
    }

    /// The share of the counted lines a test ran, from 0 to 100; `None` where the report counts no line.
    pub fn percent(&self) -> Option<f64> {
        let all = self.covered.len() + self.uncovered.len();
        (all > 0).then(|| share(self.covered.len(), all))
    }

    pub fn covered(&self) -> usize {
        self.covered.len()
    }

    pub fn uncovered(&self) -> usize {
        self.uncovered.len()
    }

    /// Adds what `other` says of the same file, a line run in either counting as run.
    pub fn merge(&mut self, other: &Lines) {
        for line in &other.covered {
            self.mark(*line, true);
        }
        for line in &other.uncovered {
            self.mark(*line, false);
        }
    }

    /// Notes that a block with `line` ran or did not; a line any block ran counts as run.
    fn mark(&mut self, line: u32, ran: bool) {
        if ran {
            self.uncovered.remove(&line);
            self.covered.insert(line);
        } else if !self.covered.contains(&line) {
            self.uncovered.insert(line);
        }
    }
}

fn share(part: usize, all: usize) -> f64 {
    part as f64 * 100.0 / all as f64
}

/// The files of one or more reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Coverage {
    files: BTreeMap<PathBuf, Lines>,
}

impl Coverage {
    pub fn files(&self) -> &BTreeMap<PathBuf, Lines> {
        &self.files
    }

    pub fn get(&self, path: &Path) -> Option<&Lines> {
        self.files.get(path)
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Adds the files of `other`, a line run in either counting as run.
    pub fn merge(&mut self, other: Coverage) {
        for (path, lines) in other.files {
            self.files.entry(path).or_default().merge(&lines);
        }
    }

    fn mark(&mut self, path: &Path, line: u32, ran: bool) {
        if let Some(lines) = self.files.get_mut(path) {
            lines.mark(line, ran);
        } else {
            self.files.entry(path.to_path_buf()).or_default().mark(line, ran);
        }
    }
}

/// How a report is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Format {
    /// lcov's tracefile: `SF:` names a file, `DA:line,count` counts a line, `end_of_record` ends the file.
    Lcov,
    /// Go's `-coverprofile`, which names files by import path below `module`, the path `go.mod` declares.
    Go { module: Option<String> },
}

/// A run with coverage: the command, and the report it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub command: Command,
    /// The report the run writes, in the scratch folder.
    pub report: PathBuf,
    pub format: Format,
}

/// Why a tool cannot run with coverage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// The program that measures it is not on the PATH.
    Missing(&'static str),
    /// Dango does not measure the tool's coverage.
    Unsupported,
}

impl Tool {
    /// Whether the tool runs with coverage on `path`, the login shell's PATH.
    pub fn coverage_ready(self, path: Option<&str>) -> Result<(), Unavailable> {
        self.coverage_measured()?;
        match self {
            Tool::Cargo | Tool::Nextest if !crate::on_path(path, "cargo-llvm-cov") => {
                Err(Unavailable::Missing("cargo-llvm-cov"))
            }
            _ => Ok(()),
        }
    }

    /// Whether Dango measures the tool's coverage at all, which is all this Mac knows of a server's tools.
    pub fn coverage_measured(self) -> Result<(), Unavailable> {
        match self {
            Tool::Bun => Err(Unavailable::Unsupported),
            _ => Ok(()),
        }
    }

    /// What the project needs installed for a report, which a run without one hints at.
    pub fn coverage_needs(self) -> Option<&'static str> {
        match self {
            Tool::Cargo | Tool::Nextest => Some("cargo-llvm-cov"),
            Tool::Pytest => Some("pytest-cov"),
            Tool::Vitest => Some("@vitest/coverage-v8"),
            Tool::Go | Tool::Jest | Tool::Bun => None,
        }
    }

    /// The run of `scope` in `root` with coverage, its report in the folder `scratch`; `path` is the login shell's
    /// PATH.
    pub fn coverage(self, root: &Path, scope: &Scope, scratch: &Path, path: Option<&str>) -> Result<Plan, Unavailable> {
        self.coverage_ready(path)?;
        self.coverage_plan(root, scope, scratch)
    }

    /// The run of `scope` in `root` with coverage on a server, its report in the folder `scratch` there; this Mac
    /// cannot look at the PATH there, so a run without the program that measures writes no report.
    pub fn coverage_there(self, root: &Path, scope: &Scope, scratch: &Path) -> Result<Plan, Unavailable> {
        self.coverage_measured()?;
        self.coverage_plan(root, scope, scratch)
    }

    fn coverage_plan(self, root: &Path, scope: &Scope, scratch: &Path) -> Result<Plan, Unavailable> {
        let folder = scratch.join("coverage");
        let mut command = self.run(root, scope, Some(scratch));
        let flag = |name: &str, path: &Path| format!("{name}={}", path.display());
        let report = match self {
            Tool::Cargo | Tool::Nextest => {
                let report = folder.join(format!("{}.info", self.slug()));
                let skip = if self == Tool::Nextest { 2 } else { 1 };
                let mut args = vec!["llvm-cov".to_string()];
                if self == Tool::Nextest {
                    args.push("nextest".into());
                }
                args.extend(["--lcov".into(), "--output-path".into(), report.display().to_string()]);
                args.extend(command.args.drain(..).skip(skip));
                command.args = args;
                report
            }
            Tool::Go => {
                let report = folder.join("go.out");
                command.args.insert(1, flag("-coverprofile", &report));
                report
            }
            Tool::Pytest => {
                let report = folder.join("pytest.info");
                command.args.push(flag("--cov", root));
                command.args.push(format!("--cov-report=lcov:{}", report.display()));
                // coverage.py keeps its data file in the folder it runs in unless told otherwise.
                command.env.push((
                    "COVERAGE_FILE".into(),
                    folder.join("pytest.coverage").display().to_string(),
                ));
                report
            }
            Tool::Vitest => {
                let directory = folder.join("vitest");
                let options = [
                    "--coverage.enabled=true".to_string(),
                    "--coverage.reporter=lcovonly".to_string(),
                    flag("--coverage.reportsDirectory", &directory),
                ];
                insert(&mut command.args, 2, options);
                directory.join("lcov.info")
            }
            Tool::Jest => {
                let directory = folder.join("jest");
                // Jest's array options take the words after them, so these come before any file.
                let options = [
                    "--coverage".to_string(),
                    "--coverageReporters=lcovonly".to_string(),
                    flag("--coverageDirectory", &directory),
                ];
                insert(&mut command.args, 1, options);
                directory.join("lcov.info")
            }
            Tool::Bun => return Err(Unavailable::Unsupported),
        };
        command.files.push((report.clone(), String::new()));
        let format = match self {
            Tool::Go => Format::Go {
                module: go::module(root),
            },
            _ => Format::Lcov,
        };
        Ok(Plan {
            command,
            report,
            format,
        })
    }

    fn slug(self) -> &'static str {
        match self {
            Tool::Cargo => "cargo",
            Tool::Nextest => "nextest",
            Tool::Go => "go",
            Tool::Pytest => "pytest",
            Tool::Vitest => "vitest",
            Tool::Jest => "jest",
            Tool::Bun => "bun",
        }
    }
}

/// Puts `options` into `args` before the argument at `at`.
fn insert(args: &mut Vec<String>, at: usize, options: [String; 3]) {
    let rest = args.split_off(at.min(args.len()));
    args.extend(options);
    args.extend(rest);
}

/// The report file `report` in `format` as [`read_report`] takes it, empty where the tool wrote none; it waits on the
/// disk, so it belongs on a lane.
pub fn read_file(
    format: &Format,
    report: &Path,
    root: &Path,
) -> std::io::Result<(Coverage, BTreeMap<PathBuf, SystemTime>)> {
    let text = match std::fs::read(report) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    Ok(read_report(format, &text, root))
}

/// The report `text` in `format` as [`read`] takes it, with when each of its files was last written; it waits on the
/// disk, so it belongs on a lane.
pub fn read_report(format: &Format, text: &str, root: &Path) -> (Coverage, BTreeMap<PathBuf, SystemTime>) {
    let coverage = read(format, text, root);
    let written = (coverage.files.keys())
        .filter_map(|path| Some((path.clone(), std::fs::metadata(path).and_then(|m| m.modified()).ok()?)))
        .collect();
    (coverage, written)
}

/// The files of the report `text` in `format`, its relative paths taken from `root`, the folder the tool ran in.
pub fn read(format: &Format, text: &str, root: &Path) -> Coverage {
    match format {
        Format::Lcov => lcov(text, root),
        Format::Go { module } => go_profile(text, root, module.as_deref()),
    }
}

/// The files of an lcov tracefile.
pub fn lcov(text: &str, root: &Path) -> Coverage {
    let mut out = Coverage::default();
    let mut file: Option<PathBuf> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(path) = line.strip_prefix("SF:") {
            file = (!path.is_empty()).then(|| root.join(path));
        } else if line == "end_of_record" {
            file = None;
        } else if let (Some(file), Some(rest)) = (&file, line.strip_prefix("DA:")) {
            let mut parts = rest.split(',');
            let (Some(number), Some(count)) = (parts.next(), parts.next()) else {
                continue;
            };
            let (Ok(number), Some(ran)) = (number.trim().parse::<u32>(), ran(count)) else {
                continue;
            };
            if number > 0 {
                out.mark(file, number, ran);
            }
        }
    }
    out
}

/// Whether an execution count says the line ran; some tools write counts past 64 bits or as floats.
fn ran(count: &str) -> Option<bool> {
    let count = count.trim();
    if count.is_empty() {
        return None;
    }
    if count.bytes().all(|b| b.is_ascii_digit()) {
        return Some(count.bytes().any(|b| b != b'0'));
    }
    count.parse::<f64>().ok().filter(|c| c.is_finite()).map(|c| c > 0.0)
}

/// The files of a Go coverage profile: after the `mode:` line, `file.go:line.column,line.column statements count` per
/// block.
pub fn go_profile(text: &str, root: &Path, module: Option<&str>) -> Coverage {
    let mut out = Coverage::default();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("mode:") {
            continue;
        }
        let Some((first, last, ran, file)) = block(line) else {
            continue;
        };
        let path = go::file_of(root, module, file);
        for number in first..=last {
            out.mark(&path, number, ran);
        }
    }
    out
}

/// The first and last line of a profile's block, whether it ran, and the file it is in.
fn block(line: &str) -> Option<(u32, u32, bool, &str)> {
    let mut parts = line.rsplitn(3, ' ');
    let count = parts.next()?;
    let _statements = parts.next()?;
    let place = parts.next()?;
    let (file, range) = place.rsplit_once(':')?;
    let (start, end) = range.split_once(',')?;
    let line_of = |at: &str| at.split_once('.').map_or(at, |(line, _)| line).parse::<u32>().ok();
    let (first, last) = (line_of(start)?, line_of(end)?);
    if file.is_empty() || first == 0 || last < first || last - first > LONGEST_BLOCK {
        return None;
    }
    Some((first, last, ran(count)?, file))
}

#[cfg(test)]
mod tests;

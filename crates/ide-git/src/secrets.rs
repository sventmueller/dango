//! The secrets check before a commit or push (I4), with gitleaks when the login shell's PATH has it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::id::CommitId;
use crate::repo::Repository;
use crate::run::{Call, Git};
use crate::untrusted::Policy;

/// The exit code gitleaks is told to use for findings, so that 1 still means it failed.
const LEAKS_FOUND: i32 = 3;

/// The outcome of a secrets check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretScan {
    /// gitleaks is not on the login shell's PATH, so nothing was checked.
    NotInstalled,
    Clean,
    /// Possible secrets; their values are not included.
    Found(Vec<Finding>),
}

/// A possible secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The gitleaks rule, such as `github-pat`.
    pub rule: String,
    /// What the rule looks for.
    pub description: String,
    /// The file, relative to the repository's root.
    pub file: PathBuf,
    pub line: u32,
    pub end_line: u32,
    /// The commit it is in; `None` for staged changes.
    pub commit: Option<CommitId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Report {
    #[serde(rename = "RuleID")]
    rule_id: String,
    #[serde(default)]
    description: String,
    file: String,
    #[serde(default)]
    start_line: u32,
    #[serde(default)]
    end_line: u32,
    #[serde(default)]
    commit: String,
}

impl Repository {
    /// Checks what is staged, before a commit.
    pub fn scan_staged(&self) -> Result<SecretScan> {
        if self.git().is_there() {
            return scan_there(self, &["diff", "--cached"]);
        }
        self.scan(&["--staged"])
    }

    /// Checks the commits of HEAD that no remote-tracking branch has, before a push.
    pub fn scan_unpushed(&self) -> Result<SecretScan> {
        if self.head()?.is_none() {
            return Ok(SecretScan::Clean);
        }
        if self.git().is_there() {
            return scan_there(self, &["log", "-p", "--format=commit %H", "HEAD", "--not", "--remotes"]);
        }
        self.scan(&["--log-opts=HEAD --not --remotes"])
    }

    fn scan(&self, what: &[&str]) -> Result<SecretScan> {
        let mut args = vec!["git"];
        args.extend_from_slice(what);
        Ok(match self.gitleaks(&args, None)? {
            None => SecretScan::NotInstalled,
            Some(findings) if findings.is_empty() => SecretScan::Clean,
            Some(findings) => SecretScan::Found(findings),
        })
    }

    /// Runs `gitleaks <command>` on the repository, or on `input` for its `stdin` command; `None` when the login
    /// shell's PATH has no gitleaks.
    pub(crate) fn gitleaks(&self, command: &[&str], input: Option<Vec<u8>>) -> Result<Option<Vec<Finding>>> {
        gitleaks(self.git(), self.root(), &self.pinned(), command, input)
    }
}

/// Checks what `git <command>` prints there, a patch, with gitleaks on this Mac (E212): gitleaks reads the lines the
/// patch adds over its standard input, as it cannot read the repository there, and each finding is placed back at
/// its file, line and commit.
fn scan_there(repo: &Repository, command: &[&str]) -> Result<SecretScan> {
    let mut args = vec!["-c", "core.quotepath=false", "-c", "diff.suppressBlankEmpty=false"];
    args.extend_from_slice(command);
    args.extend([
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "-U0",
    ]);
    let patch = repo.git().ok(repo.call(args))?;
    let (text, places) = added_lines(&patch.stdout)?;
    if places.is_empty() {
        return Ok(SecretScan::Clean);
    }
    let empty = ide_process::private_dir::PrivateDir::new("ide-git-scan")?;
    let Some(findings) = gitleaks(repo.git(), empty.path(), &[], &["stdin"], Some(text))? else {
        return Ok(SecretScan::NotInstalled);
    };
    let placed: Vec<Finding> = findings
        .into_iter()
        .map(|finding| {
            let at = |line: u32| places.get(line.saturating_sub(1) as usize);
            let Some((file, line, commit)) = at(finding.line).cloned() else {
                return finding;
            };
            let end = at(finding.end_line)
                .filter(|end| end.0 == file)
                .map_or(line, |end| end.1);
            Finding {
                file,
                line,
                end_line: end.max(line),
                commit,
                ..finding
            }
        })
        .collect();
    Ok(if placed.is_empty() {
        SecretScan::Clean
    } else {
        SecretScan::Found(placed)
    })
}

/// The gitleaks rules a work order's diff is checked with (C52): frozen from the user's working copy, never read from
/// the order's worktree, so an allowlist the builder adds to `.gitleaks.toml` or `.gitleaksignore`, or a
/// `gitleaks:allow` comment it writes, lets nothing through.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrozenRules {
    /// The frozen `.gitleaks.toml`; `None` for gitleaks' own rules, or those `GITLEAKS_CONFIG` names in the login
    /// shell's environment.
    pub config: Option<PathBuf>,
    /// The frozen `.gitleaksignore`; `None` for none.
    pub ignore: Option<PathBuf>,
}

impl Git {
    /// Checks `text`, such as a work order's diff, with the `rules` frozen from the user's working copy (C52):
    /// gitleaks runs in an empty folder of its own with `--config` and `--gitleaks-ignore-path` pointing at the frozen
    /// files, and with `--ignore-gitleaks-allow`, so nothing in the scanned text or its folder can allow a finding.
    /// Without gitleaks the answer is `SecretScan::NotInstalled`, which a proof lists first (F75).
    pub fn scan_text_frozen(&self, text: &str, rules: &FrozenRules) -> Result<SecretScan> {
        let empty = ide_process::private_dir::PrivateDir::new("ide-git-scan")?;
        let ignore = rules.ignore.as_deref().unwrap_or(empty.path());
        let mut args = vec![
            "stdin".to_string(),
            "--ignore-gitleaks-allow".to_string(),
            format!("--gitleaks-ignore-path={}", ignore.display()),
        ];
        if let Some(config) = &rules.config {
            args.push(format!("--config={}", config.display()));
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Ok(
            match gitleaks(self, empty.path(), &[], &args, Some(text.as_bytes().to_vec()))? {
                None => SecretScan::NotInstalled,
                Some(findings) if findings.is_empty() => SecretScan::Clean,
                Some(findings) => SecretScan::Found(findings),
            },
        )
    }

    /// Checks `text` that is about to leave the Mac outside a commit, such as an editor's file for a prediction, with
    /// gitleaks' own rules or those `GITLEAKS_CONFIG` names: nothing of the file's repository, neither its
    /// `.gitleaks.toml` and `.gitleaksignore` nor a `gitleaks:allow` in the text, lets a finding through (B103).
    pub fn scan_text(&self, text: &str) -> Result<SecretScan> {
        self.scan_text_frozen(text, &FrozenRules::default())
    }
}

/// Runs `gitleaks <command>` in `dir`, or on `input` for its `stdin` command; `None` when the login shell's PATH has no
/// gitleaks.
fn gitleaks(
    git: &Git,
    dir: &Path,
    env: &[(OsString, OsString)],
    command: &[&str],
    input: Option<Vec<u8>>,
) -> Result<Option<Vec<Finding>>> {
    let Some(gitleaks) = git.find("gitleaks") else {
        return Ok(None);
    };
    let mut call = Call::new(dir, command, Policy::Trusted).envs(env).args([
        "--no-banner",
        "--no-color",
        "--redact",
        "--report-format=json",
        "--report-path=-",
        "--log-level=error",
        &format!("--exit-code={LEAKS_FOUND}"),
    ]);
    call = match input {
        Some(input) => call.input(input),
        None => call.args(["."]),
    };
    let output = git.run_program(&gitleaks, call)?;
    // gitleaks exits with 0 even when git failed under it, and says so only in its log.
    let failed = output
        .stderr
        .lines()
        .any(|l| l.contains(" ERR ") || l.contains(" FTL "));
    if !(output.code == 0 || output.code == LEAKS_FOUND) || (failed && output.code == 0) {
        return Err(Error::Failed {
            command: format!("gitleaks {}", command.first().unwrap_or(&"")),
            code: Some(output.code),
            output: output.said(),
        });
    }
    findings(output.code, &output.stdout).map(Some)
}

/// The findings in the `report` of a gitleaks that ended with `code`; an error when the two contradict each other, so
/// that a finding whose report is lost never counts as none.
fn findings(code: i32, report: &[u8]) -> Result<Vec<Finding>> {
    let findings = parse(report)?;
    if code == LEAKS_FOUND && findings.is_empty() {
        return Err(Error::Unexpected {
            what: "gitleaks found something and reported nothing".to_string(),
        });
    }
    Ok(findings)
}

/// A place in a patch: the file, the line in its new version, and the commit for a patch of `git log -p`.
type Placed = (PathBuf, u32, Option<CommitId>);

/// The lines `patch` adds, one per line, and where each stands, in the same order; an error where the patch cannot be
/// followed, so that a line that was not checked never counts as clean.
fn added_lines(patch: &[u8]) -> Result<(Vec<u8>, Vec<Placed>)> {
    let lost = |raw: &[u8]| Error::Unexpected {
        what: format!(
            "a patch with the line {:?}",
            String::from_utf8_lossy(raw.get(..40).unwrap_or(raw))
        ),
    };
    let (mut text, mut places) = (Vec::new(), Vec::new());
    let (mut file, mut commit): (Option<PathBuf>, Option<CommitId>) = (None, None);
    let mut hunk = Hunk::default();
    for raw in patch.strip_suffix(b"\n").unwrap_or(patch).split(|&byte| byte == b'\n') {
        if hunk.old > 0 || hunk.new > 0 {
            match raw.first() {
                Some(b'+') if hunk.new > 0 => {
                    let path = file.clone().ok_or_else(|| lost(raw))?;
                    text.extend_from_slice(raw.get(1..).unwrap_or_default());
                    text.push(b'\n');
                    places.push((path, hunk.line, commit.clone()));
                    hunk.new -= 1;
                    hunk.line += 1;
                }
                Some(b'-') if hunk.old > 0 => hunk.old -= 1,
                Some(b' ') if hunk.old > 0 && hunk.new > 0 => {
                    hunk.old -= 1;
                    hunk.new -= 1;
                    hunk.line += 1;
                }
                Some(b'\\') => {}
                _ => return Err(lost(raw)),
            }
        } else if let Some(hash) = raw.strip_prefix(b"commit ") {
            commit = Some(CommitId::from_git(String::from_utf8_lossy(hash).trim()));
        } else if let Some(name) = raw.strip_prefix(b"+++ ") {
            let name = crate::path::unquoted(name.strip_suffix(b"\t").unwrap_or(name));
            file = (name != b"/dev/null").then(|| crate::path::from_bytes(name.strip_prefix(b"b/").unwrap_or(&name)));
        } else if raw.starts_with(b"@@") {
            hunk = hunk_of(raw).ok_or_else(|| lost(raw))?;
        }
    }
    if hunk.old > 0 || hunk.new > 0 {
        return Err(lost(b""));
    }
    Ok((text, places))
}

/// What is left to read of a hunk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Hunk {
    /// The lines it still has of the old version.
    old: u32,
    /// The lines it still has of the new version.
    new: u32,
    /// The number of the next line in the new version.
    line: u32,
}

/// The hunk whose header is `header`, such as `@@ -1,2 +3,4 @@`.
fn hunk_of(header: &[u8]) -> Option<Hunk> {
    let text = String::from_utf8_lossy(header);
    let mut words = text.strip_prefix("@@ ")?.split(' ');
    let range = |word: &str| -> Option<(u32, u32)> {
        match word.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((word.parse().ok()?, 1)),
        }
    };
    let (_, old) = range(words.next()?.strip_prefix('-')?)?;
    let (line, new) = range(words.next()?.strip_prefix('+')?)?;
    Some(Hunk { old, new, line })
}

fn parse(report: &[u8]) -> Result<Vec<Finding>> {
    let text = String::from_utf8_lossy(report);
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let reports: Vec<Report> = serde_json::from_str(text.trim()).map_err(|e| Error::Unexpected {
        what: format!("gitleaks report: {e}"),
    })?;
    Ok(reports
        .into_iter()
        .map(|r| Finding {
            rule: r.rule_id,
            description: r.description,
            file: PathBuf::from(r.file),
            line: r.start_line,
            end_line: r.end_line.max(r.start_line),
            commit: (!r.commit.is_empty()).then(|| CommitId::from_git(r.commit)),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_added_lines_of_a_patch_keep_their_file_line_and_commit() {
        let patch = b"commit 0a85\ndiff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,0 +2,2 @@\n+one\n+two\n\
diff --git a/b c.env b/b c.env\nnew file mode 100644\n--- /dev/null\n+++ b/b c.env\n@@ -0,0 +1 @@\n+TOKEN=x\n-old\n";
        let (text, places) = added_lines(patch).unwrap();
        assert_eq!(text, b"one\ntwo\nTOKEN=x\n");
        let commit = Some(CommitId::from_git("0a85"));
        assert_eq!(
            places,
            [
                (PathBuf::from("a.txt"), 2, commit.clone()),
                (PathBuf::from("a.txt"), 3, commit.clone()),
                (PathBuf::from("b c.env"), 1, commit),
            ]
        );
        let hunk = Hunk {
            old: 2,
            new: 4,
            line: 3,
        };
        assert_eq!(hunk_of(b"@@ -1,2 +3,4 @@ fn x"), Some(hunk));
    }

    #[test]
    fn added_lines_of_quoted_names_other_prefixes_and_lines_of_pluses_are_checked() {
        let quoted = b"--- /dev/null\n+++ \"b/\\303\\234bersicht.env\"\n@@ -0,0 +1 @@\n+TOKEN=x\n";
        let (text, places) = added_lines(quoted).unwrap();
        assert_eq!(text, b"TOKEN=x\n");
        assert_eq!(places, [(PathBuf::from("Übersicht.env"), 1, None)]);
        let mnemonic = b"--- /dev/null\n+++ i/a.env\n@@ -0,0 +1 @@\n+TOKEN=x\n";
        assert_eq!(added_lines(mnemonic).unwrap().0, b"TOKEN=x\n");
        let pluses = b"--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,2 @@\n+++ x\n+TOKEN=x\n";
        assert_eq!(added_lines(pluses).unwrap().0, b"++ x\nTOKEN=x\n");
        let removed = b"--- a/n.txt\n+++ b/n.txt\n@@ -1 +1 @@\n--- x\n+@@ y\n\\ No newline at end of file\n";
        assert_eq!(added_lines(removed).unwrap().0, b"@@ y\n");
    }

    #[test]
    fn a_patch_that_cannot_be_followed_is_no_clean_one() {
        for patch in [
            &b"@@ -0,0 +1 @@\n+TOKEN=x\n"[..],
            b"+++ b/a\n@@ -0,0 +1,2 @@\n+TOKEN=x\n",
            b"+++ b/a\n@@@ -1 -1 +1 @@@\n++TOKEN=x\n",
        ] {
            assert!(added_lines(patch).is_err(), "{:?}", String::from_utf8_lossy(patch));
        }
        assert!(added_lines(b"").unwrap().1.is_empty());
    }

    #[test]
    fn the_report_gives_rule_file_and_line_without_the_secret() {
        let report = br#"[{"RuleID":"github-pat","Description":"GitHub token","StartLine":2,"EndLine":2,
            "Match":"REDACTED","Secret":"REDACTED","File":"s p.env","Commit":"","Tags":[],"Fingerprint":"x"}]"#;
        let findings = parse(report).unwrap();
        assert_eq!(
            findings,
            [Finding {
                rule: "github-pat".into(),
                description: "GitHub token".into(),
                file: PathBuf::from("s p.env"),
                line: 2,
                end_line: 2,
                commit: None,
            }]
        );
        assert!(parse(b"[]\n").unwrap().is_empty());
        assert!(parse(b"").unwrap().is_empty());
        assert!(parse(b"{not json").is_err());
    }

    #[test]
    fn a_finding_without_a_report_is_a_failed_check() {
        assert_eq!(findings(0, b"[]\n").unwrap(), []);
        for lost in [&b""[..], b"\n", b"[]\n", b"{not json"] {
            assert!(findings(LEAKS_FOUND, lost).is_err(), "{lost:?}");
        }
        let report = br#"[{"RuleID":"github-pat","File":"a"}]"#;
        assert_eq!(findings(LEAKS_FOUND, report).unwrap().len(), 1);
    }
}

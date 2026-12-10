//! Git's diffs as the iPhone shows them (E248): one file's lines with its secrets masked, and the changed files with
//! their line counts.

use ide_companion::{Change, DiffKind, DiffLine, FileChange, FileDiff, MAX_LINES, is_secret_file};
use ide_git::LineKind;
use splat_i18n::t;

/// Why a file that may hold keys is not handed out.
pub(super) fn secret_reason() -> String {
    t("Die Datei kann Schlüssel enthalten und bleibt auf dem Mac.").to_owned()
}

/// The diff of `path` from `diff`, as the iPhone shows it; a file without changes, a binary or a key file gives a
/// reason instead of lines.
pub(super) fn view(path: &str, diff: Option<&ide_git::FileDiff>) -> FileDiff {
    let empty = |reason: String| FileDiff {
        path: path.to_owned(),
        reason: Some(reason),
        ..FileDiff::default()
    };
    if is_secret_file(path) {
        return empty(secret_reason());
    }
    let Some(diff) = diff else {
        return empty(t("Die Datei hat keine Änderungen.").to_owned());
    };
    if diff.binary {
        return empty(t("Die Datei ist binär.").to_owned());
    }
    let mut lines: Vec<(DiffKind, String)> = Vec::new();
    let mut truncated = false;
    'hunks: for hunk in &diff.hunks {
        let rows = std::iter::once((DiffKind::Hunk, header(hunk))).chain(hunk.lines.iter().map(|line| {
            let kind = match line.kind {
                LineKind::Context => DiffKind::Context,
                LineKind::Added => DiffKind::Added,
                LineKind::Removed => DiffKind::Removed,
            };
            (kind, line.text().into_owned())
        }));
        for row in rows {
            if lines.len() == MAX_LINES {
                truncated = true;
                break 'hunks;
            }
            lines.push(row);
        }
    }
    let (kinds, mut texts): (Vec<DiffKind>, Vec<String>) = lines.into_iter().unzip();
    ide_core::redact::redact_lines(&mut texts);
    FileDiff {
        path: path.to_owned(),
        lines: kinds
            .into_iter()
            .zip(texts)
            .map(|(kind, text)| DiffLine { kind, text })
            .collect(),
        truncated,
        reason: None,
    }
}

/// A hunk's `@@` line as git writes it.
fn header(hunk: &ide_git::Hunk) -> String {
    let side = |start: u32, count: u32| {
        if count == 1 {
            start.to_string()
        } else {
            format!("{start},{count}")
        }
    };
    let mut line = format!(
        "@@ -{} +{} @@",
        side(hunk.old_start, hunk.old_count),
        side(hunk.new_start, hunk.new_count)
    );
    if !hunk.section.is_empty() {
        line.push(' ');
        line.push_str(&hunk.section);
    }
    line
}

/// The path of `diff` as the iPhone names it.
pub(super) fn path_of(diff: &ide_git::FileDiff) -> String {
    diff.path().to_string_lossy().into_owned()
}

/// The file `diff` changes, with its added and removed lines; a binary file has no counts.
pub(super) fn change_of(diff: &ide_git::FileDiff) -> FileChange {
    let count = |kind: LineKind| {
        let lines = diff
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == kind)
            .count();
        (!diff.binary).then(|| u32::try_from(lines).unwrap_or(u32::MAX))
    };
    FileChange {
        path: path_of(diff),
        change: match diff.change {
            ide_git::Change::Added => Change::Added,
            ide_git::Change::Deleted => Change::Deleted,
            ide_git::Change::Renamed { .. } | ide_git::Change::Copied { .. } => Change::Renamed,
            ide_git::Change::Modified | ide_git::Change::Unmerged => Change::Modified,
        },
        added: count(LineKind::Added),
        removed: count(LineKind::Removed),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ide_git::{Hunk, Line};

    use super::*;

    fn line(kind: LineKind, text: &str) -> Line {
        Line {
            kind,
            old_number: None,
            new_number: None,
            content: text.as_bytes().to_vec(),
            missing_newline: false,
        }
    }

    fn diff(lines: Vec<Line>) -> ide_git::FileDiff {
        ide_git::FileDiff {
            old_path: Some(PathBuf::from("src/a.rs")),
            new_path: Some(PathBuf::from("src/a.rs")),
            change: ide_git::Change::Modified,
            old_mode: None,
            new_mode: None,
            binary: false,
            hunks: vec![Hunk {
                old_start: 3,
                old_count: 2,
                new_start: 3,
                new_count: 1,
                section: "fn main()".into(),
                lines,
            }],
        }
    }

    #[test]
    fn a_diff_becomes_lines_under_its_hunk_header_with_secrets_masked() {
        let diff = diff(vec![
            line(LineKind::Context, "keep"),
            line(
                LineKind::Removed,
                "token = \"ghp_abcdefghijklmnopqrstuvwxyz0123456789\"",
            ),
            line(LineKind::Added, "new"),
        ]);
        let view = view("src/a.rs", Some(&diff));
        let kinds: Vec<DiffKind> = view.lines.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            [DiffKind::Hunk, DiffKind::Context, DiffKind::Removed, DiffKind::Added]
        );
        assert_eq!(view.lines[0].text, "@@ -3,2 +3 @@ fn main()");
        assert!(!view.lines[2].text.contains("ghp_"));
        assert!(view.reason.is_none());
        let change = change_of(&diff);
        assert_eq!((change.added, change.removed), (Some(1), Some(1)));
        assert_eq!(change.path, "src/a.rs");
    }

    #[test]
    fn a_long_diff_is_cut_and_key_files_and_binaries_give_a_reason() {
        let long = diff(
            (0..MAX_LINES + 10)
                .map(|n| line(LineKind::Added, &n.to_string()))
                .collect(),
        );
        let view = view("src/a.rs", Some(&long));
        assert_eq!(view.lines.len(), MAX_LINES);
        assert!(view.truncated);
        assert!(super::view(".env", Some(&long)).reason.is_some());
        assert!(super::view(".env", Some(&long)).lines.is_empty());
        assert!(super::view("src/a.rs", None).reason.is_some());
        let mut binary = diff(Vec::new());
        binary.binary = true;
        assert!(super::view("src/a.rs", Some(&binary)).reason.is_some());
        assert_eq!(change_of(&binary).added, None);
    }
}

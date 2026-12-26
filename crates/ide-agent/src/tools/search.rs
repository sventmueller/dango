//! Searching contents with the project search and finding files by glob, both honouring the ignore files and
//! leaving out credentials and keys (E357).

use std::path::PathBuf;
use std::time::SystemTime;

use ide_project::{SearchOptions, search};
use serde_json::Value;

use ide_thread::ToolOutput;

use super::{Outcome, number, required, text};
use crate::chat::Cancel;
use crate::notes::ToolNote;
use crate::workspace::Workspace;

/// Matches reported when the call names no limit.
const DEFAULT_MATCHES: u64 = 100;
/// The most matches one call reports.
const MAX_MATCHES: u64 = 500;
/// The most files one glob lists.
const MAX_FILES: usize = 500;

pub(super) fn grep(input: &Value, workspace: &Workspace, cancel: &Cancel) -> Result<Outcome, ToolNote> {
    let pattern = required(input, "pattern")?;
    let place = text(input, "path").map_or_else(|| workspace.root().to_path_buf(), |p| workspace.resolve(p));
    let (root, file) = if place.is_file() {
        let name = place.file_name().map(|n| n.to_string_lossy().into_owned());
        (place.parent().map(PathBuf::from).unwrap_or(place.clone()), name)
    } else {
        (place.clone(), None)
    };
    let mut options = SearchOptions::new(pattern);
    options.regex = !input.get("literal").and_then(Value::as_bool).unwrap_or(false);
    options.case_sensitive = input.get("case_sensitive").and_then(Value::as_bool).unwrap_or(true);
    options.max_results =
        usize::try_from(number(input, "max_results").unwrap_or(DEFAULT_MATCHES).min(MAX_MATCHES)).unwrap_or(100);
    options.include = match file {
        Some(name) => vec![only(&name)],
        None => text(input, "glob").map(str::to_string).into_iter().collect(),
    };
    let mut lines = Vec::new();
    let secrets = workspace.secrets();
    let summary = search(&root, &options, cancel, |found| {
        if crate::workspace::secret(&found.path, &secrets) {
            return;
        }
        let shown = workspace.display(&found.path);
        for line in found.lines {
            lines.push((shown.clone(), line.line, line.preview.text));
        }
    })
    .map_err(|e| ToolNote::Pattern(e.to_string()))?;
    if cancel.is_cancelled() {
        return Err(ToolNote::Cancelled);
    }
    lines.sort();
    let results = u64::try_from(lines.len()).unwrap_or(u64::MAX);
    if lines.is_empty() {
        return Ok(Outcome {
            results: Some(0),
            ..Outcome::quiet(super::NO_MATCHES)
        });
    }
    let found: Vec<String> = lines
        .into_iter()
        .map(|(path, line, preview)| format!("{path}:{line}: {preview}"))
        .collect();
    let mut content = found.join("\n");
    if summary.limit_reached {
        content.push_str(&format!(
            "\n(stopped at {} matches; narrow the search for more)",
            options.max_results
        ));
    }
    Ok(Outcome {
        content,
        output: Some(ToolOutput::Text(found.join("\n"))),
        results: Some(results),
        ..Outcome::default()
    })
}

/// The glob, in `.gitignore` syntax, of the file `name` in the searched folder itself and of nothing else.
fn only(name: &str) -> String {
    let mut glob = String::from("/");
    for letter in name.chars() {
        match letter {
            // A space at the end of a pattern counts only inside brackets.
            ' ' => glob.push_str("[ ]"),
            '*' | '?' | '[' | ']' | '{' | '}' | '\\' => glob.extend(['\\', letter]),
            _ => glob.push(letter),
        }
    }
    glob
}

pub(super) fn glob(input: &Value, workspace: &Workspace, cancel: &Cancel) -> Result<Outcome, ToolNote> {
    let pattern = required(input, "pattern")?;
    let base = text(input, "path").map_or_else(|| workspace.root().to_path_buf(), |p| workspace.resolve(p));
    let matcher = globset::GlobBuilder::new(pattern)
        .literal_separator(true)
        .build()
        .map_err(|e| ToolNote::Pattern(e.to_string()))?
        .compile_matcher();
    let secrets = workspace.secrets();
    let mut unread = Vec::new();
    let mut found: Vec<(SystemTime, PathBuf)> = ignore::WalkBuilder::new(&base)
        .build()
        .take_while(|_| !cancel.is_cancelled())
        .filter_map(|entry| entry.map_err(|error| unread.push(error.to_string())).ok())
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .filter(|entry| !crate::workspace::secret(entry.path(), &secrets))
        .filter(|entry| {
            entry
                .path()
                .strip_prefix(&base)
                .is_ok_and(|relative| matcher.is_match(relative))
        })
        .map(|entry| {
            // Only the order needs the time.
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (modified, entry.into_path())
        })
        .collect();
    if cancel.is_cancelled() {
        return Err(ToolNote::Cancelled);
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let total = found.len();
    let unread = match unread.as_slice() {
        [] => String::new(),
        [first, ..] => format!("\n({} places could not be read, such as {first})", unread.len()),
    };
    if total == 0 {
        return Ok(Outcome {
            results: Some(0),
            ..Outcome::quiet(format!("{}{unread}", super::NO_FILES))
        });
    }
    let listed: Vec<String> = found
        .iter()
        .take(MAX_FILES)
        .map(|(_, path)| workspace.display(path))
        .collect();
    let mut content = listed.join("\n");
    if total > MAX_FILES {
        content.push_str(&format!("\n({} more files; narrow the pattern)", total - MAX_FILES));
    }
    content.push_str(&unread);
    Ok(Outcome {
        content,
        output: Some(ToolOutput::Text(listed.join("\n"))),
        results: u64::try_from(total).ok(),
        ..Outcome::default()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::http::Http;

    #[test]
    fn a_folder_that_cannot_be_read_is_told_and_not_taken_for_an_empty_one() {
        let dir = ide_core::testing::scratch("agent-glob");
        std::fs::write(dir.join("a.rs"), "").unwrap();
        let supervisor = ide_process::Supervisor::new();
        let workspace = Workspace::new(dir.path(), Vec::new(), supervisor, Http::new()).unwrap();
        let found = |input: Value| glob(&input, &workspace, &Cancel::new()).unwrap().content;
        assert_eq!(found(json!({"pattern": "*.rs"})), "a.rs");
        assert_eq!(found(json!({"pattern": "*.py"})), super::super::NO_FILES);
        let missing = found(json!({"pattern": "*.rs", "path": "gone"}));
        assert!(missing.contains("could not be read"), "{missing}");
    }

    #[test]
    fn a_file_is_searched_by_its_name_and_not_by_a_pattern_of_it() {
        let dir = ide_core::testing::scratch("agent-grep-file");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("[id].tsx"), "needle one").unwrap();
        std::fs::write(dir.join("mod.rs"), "needle two").unwrap();
        std::fs::write(dir.join("sub/mod.rs"), "needle three").unwrap();
        let supervisor = ide_process::Supervisor::new();
        let workspace = Workspace::new(dir.path(), Vec::new(), supervisor, Http::new()).unwrap();
        let found = |path: &str| {
            grep(&json!({"pattern": "needle", "path": path}), &workspace, &Cancel::new())
                .unwrap()
                .content
        };
        assert!(found("[id].tsx").contains("needle one"));
        let one = found("mod.rs");
        assert!(one.contains("needle two") && !one.contains("needle three"), "{one}");
        std::fs::write(dir.join("a {b} *.txt"), "needle four").unwrap();
        assert!(found("a {b} *.txt").contains("needle four"));
    }

    #[test]
    fn a_cancelled_search_ends_without_a_result() {
        let dir = ide_core::testing::scratch("agent-search-cancelled");
        std::fs::write(dir.join("a.rs"), "needle").unwrap();
        let supervisor = ide_process::Supervisor::new();
        let workspace = Workspace::new(dir.path(), Vec::new(), supervisor, Http::new()).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(
            grep(&json!({"pattern": "needle"}), &workspace, &cancel),
            Err(ToolNote::Cancelled)
        );
        assert_eq!(
            glob(&json!({"pattern": "*.rs"}), &workspace, &cancel),
            Err(ToolNote::Cancelled)
        );
    }
}

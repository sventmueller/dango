//! What the language servers found and changed, as an agent reads it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_agent_core::language::{self, Call as Caller, Changed, CodeAction, Entry, Location, Symbol, Type};
use ide_core::small_file::{self, Links};
use ide_mcp::reading::foreign;

use super::folders::Folders;

/// The most places, symbols or problems one answer lists.
const MOST: usize = 200;

/// The most symbols the outline of a file lists, how deep it indents them, and the most characters of a hover.
const LONGEST_OUTLINE: usize = 1000;
const DEEPEST: usize = 12;
const LONGEST_HOVER: usize = 20_000;

/// The largest file read for the line of a place.
const LARGEST: u64 = 16 << 20;

/// `lines` as one answer, at most [`MOST`], or `none`.
pub(super) fn told(lines: Vec<String>, none: &str) -> String {
    at_most(MOST, lines, none)
}

fn at_most(most: usize, lines: Vec<String>, none: &str) -> String {
    if lines.is_empty() {
        return none.to_owned();
    }
    let more = lines.len().saturating_sub(most);
    let mut text = lines.into_iter().take(most).collect::<Vec<_>>().join("\n");
    if more > 0 {
        text.push_str(&format!("\n({more} more)"));
    }
    foreign("the project's code", &text)
}

/// `path:line:column: text` for each place, in order and without repeats.
pub(super) fn places(mut found: Vec<Location>, folders: &Folders) -> String {
    found.sort_by(|a, b| (&a.path, a.line, a.utf16).cmp(&(&b.path, b.line, b.utf16)));
    found.dedup_by(|a, b| (&a.path, a.line, a.utf16) == (&b.path, b.line, b.utf16));
    let mut read = Lines::default();
    // Lines beyond the cut are only counted, not read.
    let lines = found.iter().enumerate().map(|(n, place)| {
        let inside = n < MOST && read.is_inside(&place.path, folders);
        if !inside {
            return format!(
                "{}:{}: (outside your project)",
                folders.display(&place.path),
                place.line
            );
        }
        let text = place.text.clone().or_else(|| read.line(&place.path, place.line));
        let text = text.unwrap_or_default();
        format!("{}: {}", position(place, &text, folders), text.trim())
    });
    told(lines.collect(), "No places.")
}

fn position(place: &Location, text: &str, folders: &Folders) -> String {
    let column = language::column(text, place.utf16);
    format!("{}:{}:{column}", folders.display(&place.path), place.line)
}

/// The files read for places the servers do not hold, each read once.
#[derive(Default)]
struct Lines {
    files: HashMap<PathBuf, Option<String>>,
    inside: HashMap<PathBuf, bool>,
}

impl Lines {
    /// Whether `path` lies where the agent may read, its links followed: a server also names the code of packages and of
    /// other projects.
    fn is_inside(&mut self, path: &Path, folders: &Folders) -> bool {
        if let Some(inside) = self.inside.get(path) {
            return *inside;
        }
        let inside = folders.inside(path).is_ok();
        self.inside.insert(path.to_path_buf(), inside);
        inside
    }

    fn line(&mut self, path: &Path, line: u32) -> Option<String> {
        let text = self
            .files
            .entry(path.to_path_buf())
            // The place is told without its text where the file cannot be read.
            .or_insert_with(|| {
                small_file::read_to_string(path, LARGEST, Links::Refuse)
                    .inspect_err(|error| ide_core::diag::report("reading a line for an agent", error))
                    .ok()
            });
        let at = usize::try_from(line.checked_sub(1)?).ok()?;
        text.as_deref()?.lines().nth(at).map(str::to_owned)
    }
}

pub(super) fn line_of_symbol(symbol: &Symbol, folders: &Folders) -> String {
    let within = symbol.container.as_deref().map(|container| format!(" in {container}"));
    let place = format!("{}:{}", folders.display(&symbol.place.path), symbol.place.line);
    let foreign = if symbol.dependency { " (dependency)" } else { "" };
    format!(
        "{place}: {} {}{}{foreign}",
        symbol.kind,
        symbol.name,
        within.unwrap_or_default()
    )
}

pub(super) fn line_of_call(other: &Caller, folders: &Folders) -> String {
    let lines: Vec<String> = other.calls.iter().map(ToString::to_string).collect();
    format!(
        "{}:{}: {} (calls at line {})",
        folders.display(&other.place.path),
        other.place.line,
        other.name,
        lines.join(", ")
    )
}

pub(super) fn line_of_action(action: &CodeAction) -> String {
    let kind = action
        .kind
        .as_deref()
        .map(|kind| format!(" [{kind}]"))
        .unwrap_or_default();
    let note = if action.command.is_some() && !action.edits {
        " (needs a server command, so it cannot be applied here)"
    } else {
        ""
    };
    format!("{}: {}{kind}{note}", action.id, action.title)
}

/// `types` with their places.
pub(super) fn lines_of_types(types: &[Type], folders: &Folders) -> Vec<String> {
    let line = |found: &Type| {
        let place = format!("{}:{}", folders.display(&found.place.path), found.place.line);
        format!("{place}: {} {}", found.kind, found.name)
    };
    types.iter().map(line).collect()
}

/// `entries` with their lines, indented below what contains them.
pub(super) fn outline(entries: &[Entry]) -> String {
    let lines = entries.iter().map(|entry| {
        let (first, last) = entry.lines;
        let lines = if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        };
        let detail = entry.detail.as_deref().map(|detail| format!(": {}", one_line(detail)));
        format!(
            "{}{} {}{} ({lines})",
            "  ".repeat(entry.depth.min(DEEPEST)),
            entry.kind,
            one_line(&entry.name),
            detail.unwrap_or_default(),
        )
    });
    at_most(
        LONGEST_OUTLINE,
        lines.collect(),
        "The language server names no symbols in this file.",
    )
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the servers said about a symbol.
pub(super) fn hover(said: Option<String>) -> String {
    let Some(mut said) = said else {
        return "The language server says nothing about it.".to_owned();
    };
    if let Some((cut, _)) = said.char_indices().nth(LONGEST_HOVER) {
        said.truncate(cut);
        said.push_str("\n(cut off)");
    }
    foreign("the project's code", &said)
}

pub(super) fn applied(changed: &Changed, folders: &Folders) -> String {
    let mut lines: Vec<String> = (changed.files.iter())
        .map(|(path, edits)| format!("{}: {edits} changed", folders.display(path)))
        .collect();
    if lines.is_empty() {
        lines.push("No file changed.".to_owned());
    }
    for path in &changed.unsaved {
        lines.push(format!(
            "{} is open in the user's editor and changed there, not yet on disk; it is written once the editor saves it.",
            folders.display(path)
        ));
    }
    lines.extend(changed.notes.iter().cloned());
    if let Some(command) = &changed.skipped {
        lines.push(format!(
            "Its server command `{command}` did not run; it is not allowed here."
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::super::folders::tests::folders;
    use super::*;

    #[test]
    fn places_come_once_and_in_order_with_their_lines() {
        let (_, folders) = folders("mcp-code-places");
        let place = |line, utf16| Location {
            path: folders.project.join("a.rs"),
            line,
            utf16,
            text: None,
        };
        let text = places(vec![place(2, 13), place(1, 3), place(2, 13)], &folders);
        assert!(
            text.contains("a.rs:1:4: fn a() {}\na.rs:2:13: let 😀 = a();\n"),
            "{text}"
        );
    }

    #[test]
    fn a_place_outside_the_project_is_named_without_its_text() {
        let (base, folders) = folders("mcp-code-outside");
        let link = folders.project.join("link");
        std::os::unix::fs::symlink(base.join("secret"), &link).unwrap();
        let place = |path| Location {
            path,
            line: 1,
            utf16: 0,
            text: Some("the secret".into()),
        };
        let text = places(vec![place(base.join("secret")), place(link)], &folders);
        assert_eq!(text.matches("(outside your project)").count(), 2, "{text}");
        assert!(!text.contains("the secret"), "{text}");
    }

    #[test]
    fn a_long_answer_says_how_much_is_missing() {
        let lines = (0..MOST + 5).map(|n| n.to_string()).collect();
        assert!(told(lines, "none").contains("(5 more)"));
        assert_eq!(told(Vec::new(), "none"), "none");
    }

    #[test]
    fn an_outline_indents_what_a_symbol_contains() {
        let entry = |name: &str, detail: Option<&str>, lines, depth| Entry {
            name: name.into(),
            kind: "function".into(),
            detail: detail.map(str::to_owned),
            lines,
            depth,
        };
        let text = outline(&[entry("a", None, (1, 9), 0), entry("b", Some("fn(\n u8)"), (2, 2), 1)]);
        assert!(text.contains("function a (1-9)\n  function b: fn( u8) (2)"), "{text}");
        assert!(outline(&[]).contains("no symbols"));
    }

    #[test]
    fn a_change_says_what_is_not_on_disk_yet() {
        let (_, folders) = folders("mcp-code-unsaved");
        let file = folders.project.join("a.rs");
        let changed = Changed {
            files: vec![(file.clone(), 2)],
            unsaved: vec![file],
            notes: vec!["A note.".into()],
            ..Changed::default()
        };
        let text = applied(&changed, &folders);
        assert!(text.starts_with("a.rs: 2 changed\na.rs is open"), "{text}");
        assert!(text.ends_with("A note."), "{text}");
    }

    #[test]
    fn a_long_hover_is_cut_and_an_empty_one_says_so() {
        assert!(hover(Some("😀".repeat(LONGEST_HOVER + 1))).contains("(cut off)"));
        assert!(!hover(Some("fn a()".into())).contains("(cut off)"));
        assert!(hover(None).contains("says nothing"));
    }
}

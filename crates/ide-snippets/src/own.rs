//! The user's own snippet files, one per language in one folder.

use std::io;
use std::path::{Path, PathBuf};

use crate::language::Language;

/// The extensions a language's file may have. The app makes the first, in which the JSON server allows comments; packages
/// and VS Code make the second.
const EXTENSIONS: [&str; 2] = ["jsonc", "json"];

/// The user's file for `language` in `folder`, made with an example under the comment lines `explained` if there is
/// none yet. It waits for the disk, so never on the main thread.
pub fn file(folder: &Path, language: &Language, explained: &[&str]) -> io::Result<PathBuf> {
    ide_core::main_guard::blocking("the user's snippet file");
    let stem = language.file_stem();
    let [first, second] = EXTENSIONS.map(|extension| folder.join(format!("{stem}.{extension}")));
    // A link that leads nowhere now is the user's file too, so it is not passed over.
    let there = |path: &Path| match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    };
    for path in [&first, &second] {
        if there(path)? {
            return Ok(path.clone());
        }
    }
    ide_core::atomic_write::write(&first, starter(explained).as_bytes())?;
    Ok(first)
}

/// A file without a snippet yet: the lines `explained` and an example, all as comments.
fn starter(explained: &[&str]) -> String {
    const EXAMPLE: &str = r#""Example": {
  "prefix": "example",
  "body": ["${1:name}($2) {", "\t$0", "}"],
  "description": "…"
}"#;
    let mut text = String::from("{\n");
    for line in explained.iter().flat_map(|part| part.lines()).chain(EXAMPLE.lines()) {
        text.push_str("  // ");
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("}\n");
    text
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;

    use super::*;
    use crate::{Library, Sources};

    #[test]
    fn a_missing_file_is_made_with_an_example_that_works_once_uncommented() {
        let dir = scratch("snippets-own");
        let own = dir.join("snippets");
        let tsx = Language::named("tsx");
        let path = file(&own, &tsx, &["One.\nTwo."]).unwrap();
        assert_eq!(path, own.join("tsx.jsonc"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\n  // One.\n  // Two.\n  // \"Example\""), "{text}");
        let sources = Sources {
            own: own.clone(),
            installed: vec![],
        };
        let found = Library::default().find(&sources, &tsx);
        assert!(found.templates.is_empty() && found.problems.is_empty(), "{found:?}");
        let example: String = text
            .lines()
            .filter(|line| !line.ends_with('.'))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, example.replace("//", "")).unwrap();
        let found = Library::default().find(&sources, &tsx);
        assert_eq!(found.templates[0].prefixes, ["example"], "{found:?}");
    }

    #[test]
    fn a_file_that_is_there_is_left_as_it_is_whichever_extension_it_has() {
        let dir = scratch("snippets-kept");
        let rust = Language::named("rust");
        std::fs::write(dir.join("rust.json"), "mine").unwrap();
        let path = file(&dir, &rust, &[]).unwrap();
        assert_eq!(path, dir.join("rust.json"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "mine");
        assert!(!dir.join("rust.jsonc").exists());
    }
}

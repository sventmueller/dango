//! No reference to the origin of Phase 24's ideas (C1 in docs/phase-24.md): the name of the editor those ideas came
//! from appears as a whole word, in any case, only where that editor is a subject of its own, as the app the
//! comparison measures, an ACP client in the registry's fixture or a language id. The work is an implementation of
//! its own, whose code is under another licence.

use std::path::Path;

use crate::source::relative;

/// The name the rule looks for, spelled out of parts so that this file does not hold it.
const WORD: &str = concat!("z", "e", "d");

/// The folders the rule reads, every file in them.
const FOLDERS: [&str; 4] = ["crates", "src", "resources", "xtask/src"];

/// Where the name may stand: a file, or a folder with `/` at its end. Each must still hold it, so the list stays exact.
const ALLOWED: [&str; 10] = [
    "xtask/src/compare.rs",
    "xtask/src/compare/",
    // The usage text of `compare`, whose `--apps` names the apps it measures.
    "xtask/src/usage.rs",
    "crates/ide-acp/tests/fixtures/registry.json",
    // The gallery whose service it is, by address and as the source the user reads of.
    "crates/ide-extensions/src/gallery.rs",
    "crates/ide-lsp/src/language.rs",
    // The apps through which commands run, by their identifiers.
    "crates/ide-mac-control/src/care.rs",
    // The interface its extensions are built against, whose package and code section carry the name.
    "crates/ide-extension-service/src/bindings.rs",
    "crates/ide-extension-service/src/version.rs",
    "crates/ide-extension-service/wit/interface/",
];

/// The files below `root`'s folders that name the origin outside `ALLOWED`, and the entries of `ALLOWED` that no
/// longer do; or how many files it read.
pub(super) fn check(root: &Path) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    for folder in FOLDERS {
        collect(&root.join(folder), &mut files).map_err(|why| vec![why])?;
    }
    files.sort();
    files.dedup();
    let mut hits = Vec::new();
    for file in &files {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            // A link that leads nowhere holds no text.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(vec![format!("{}: {error}", file.display())]),
        };
        // A file with a NUL byte is binary, as for ripgrep, where three letters may come together by chance.
        if bytes.contains(&0) {
            continue;
        }
        let lines = lines_naming(&String::from_utf8_lossy(&bytes));
        if !lines.is_empty() {
            hits.push((relative(root, file), lines));
        }
    }
    let problems = judge(&hits, &ALLOWED);
    if problems.is_empty() {
        Ok(format!("{} files name no origin", files.len()))
    } else {
        Err(problems)
    }
}

/// The problems of `hits`, files with the lines that name the origin, against `allowed`.
fn judge(hits: &[(String, Vec<usize>)], allowed: &[&str]) -> Vec<String> {
    let covers = |entry: &str, file: &str| {
        if entry.ends_with('/') {
            file.starts_with(entry)
        } else {
            file == entry
        }
    };
    let mut problems: Vec<String> = hits
        .iter()
        .filter(|(file, _)| !allowed.iter().any(|entry| covers(entry, file)))
        .flat_map(|(file, lines)| {
            lines.iter().map(move |line| {
                format!(
                    "{file}:{line}: names the editor Phase 24 was compared with; the phase is an implementation of \
                     its own and names no origin (C1 in docs/phase-24.md)"
                )
            })
        })
        .collect();
    problems.extend(
        allowed
            .iter()
            .filter(|entry| !hits.iter().any(|(file, _)| covers(entry, file)))
            .map(|entry| {
                format!("{entry} no longer names the compared editor: take it off ALLOWED in xtask/src/rules/origin.rs")
            }),
    );
    problems
}

/// The numbers of the lines of `text` that hold `WORD` as a whole word in any case.
fn lines_naming(text: &str) -> Vec<usize> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            let lower = line.to_lowercase();
            lower
                .match_indices(WORD)
                .any(|(at, _)| !word(lower[..at].chars().next_back()) && !word(lower[at + WORD.len()..].chars().next()))
        })
        .map(|(n, _)| n + 1)
        .collect()
}

/// Every file below `folder`, without build output, copied crates and hidden entries.
pub(super) fn collect(folder: &Path, files: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    for path in crate::files::entries(folder)? {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if name != "target" && name != "vendor" {
                collect(&path, files)?;
            }
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upper() -> String {
        WORD.to_uppercase()
    }

    #[test]
    fn only_the_whole_word_counts_in_any_case() {
        let text = format!(
            "a\n{WORD} here\n{}.\nrazed {WORD}s {WORD}_x x{WORD}\n\"{WORD}\"",
            upper()
        );
        assert_eq!(lines_naming(&text), [2, 3, 5]);
    }

    #[test]
    fn a_hit_outside_the_list_fails_and_an_entry_without_one_must_go() {
        let hits = vec![
            ("xtask/src/compare/run.rs".to_string(), vec![3]),
            ("crates/ide-x/src/lib.rs".to_string(), vec![7, 9]),
        ];
        let problems = judge(&hits, &["xtask/src/compare/", "crates/ide-lsp/src/language.rs"]);
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[0].starts_with("crates/ide-x/src/lib.rs:7: "));
        assert!(problems[1].starts_with("crates/ide-x/src/lib.rs:9: "));
        assert!(problems[2].starts_with("crates/ide-lsp/src/language.rs no longer"));
        assert!(judge(&hits[..1], &["xtask/src/compare/"]).is_empty());
    }

    #[test]
    fn a_name_planted_in_a_real_file_fails() {
        let root = crate::root();
        let mut files = Vec::new();
        for folder in FOLDERS {
            collect(&root.join(folder), &mut files).unwrap();
        }
        let main = root.join("src/main.rs");
        assert!(files.contains(&main), "the rule does not read src/main.rs");
        let text = std::fs::read_to_string(&main).unwrap() + &format!("// {}\n", upper());
        let hits = vec![(relative(&root, &main), lines_naming(&text))];
        let problems = judge(&hits, &ALLOWED);
        assert!(problems.iter().any(|p| p.starts_with("src/main.rs:")), "{problems:?}");
    }
}

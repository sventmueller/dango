//! The snippets of the user and of installed packages, read from their files and again once those changed.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_core::small_file::{self, Links};
use ide_core::stamp::Stamp;
use ide_core::sync::LockRepairing;

use crate::file::{self, Entry, Template};
use crate::language::Language;

/// Larger files than this, in bytes, are not read; a package's largest are some hundred kilobytes.
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// More files than this in one folder are not looked at.
const MAX_FILES: usize = 1000;

/// Where snippets are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources {
    /// The folder of the user's own files, which may not exist yet.
    pub own: PathBuf,
    /// The snippet folders and snippet files of installed packages.
    pub installed: Vec<PathBuf>,
}

/// The snippets for a language, the user's own first, and the files that could not be read.
#[derive(Debug, Default)]
pub struct Found {
    pub templates: Vec<Arc<Template>>,
    pub problems: Vec<Problem>,
}

/// A snippet file, or a folder of them, that could not be read.
#[derive(Debug, Clone)]
pub struct Problem {
    pub path: PathBuf,
    /// Whether it is the user's own, which only they can put right.
    pub own: bool,
    pub why: Why,
}

/// Why a file or folder could not be read.
#[derive(Debug, Clone)]
pub enum Why {
    Io(Arc<io::Error>),
    /// It is not JSON, or not an object.
    Syntax(Arc<serde_json::Error>),
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Why::Io(error) => error.fmt(f),
            Why::Syntax(error) => error.fmt(f),
        }
    }
}

struct Read {
    stamp: Stamp,
    entries: Result<Arc<Vec<Entry>>, Why>,
}

/// The files read so far.
#[derive(Default)]
pub struct Library {
    files: Mutex<HashMap<PathBuf, Read>>,
}

impl fmt::Debug for Library {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Library").finish_non_exhaustive()
    }
}

impl Library {
    /// The snippets of `sources` for files of `language`: a file is read when it is new or changed since the last call.
    /// It waits for the disk, so never on the main thread.
    pub fn find(&self, sources: &Sources, language: &Language) -> Found {
        ide_core::main_guard::blocking("the snippet files");
        let mut found = Found::default();
        let mut files = self.files.lock_or_reset("the snippet files read");
        let mut seen = HashSet::new();
        let mut own_names: HashSet<String> = HashSet::new();
        let places = std::iter::once((&sources.own, true)).chain(sources.installed.iter().map(|path| (path, false)));
        for (place, own) in places {
            let listed = snippet_files(place).unwrap_or_else(|error| {
                found.problems.push(Problem {
                    path: place.clone(),
                    own,
                    why: Why::Io(Arc::new(error)),
                });
                vec![]
            });
            for (path, of) in listed {
                if !seen.insert(path.clone()) {
                    continue;
                }
                let entries = match current(&mut files, &path, of.as_ref(), own) {
                    Some(Ok(entries)) => entries,
                    Some(Err(why)) => {
                        found.problems.push(Problem { path, own, why });
                        continue;
                    }
                    None => continue,
                };
                for entry in entries.iter().filter(|entry| entry.serves(language)) {
                    if own {
                        own_names.insert(entry.template.name.clone());
                    } else if own_names.contains(&entry.template.name) {
                        continue;
                    }
                    found.templates.push(entry.template.clone());
                }
            }
        }
        files.retain(|path, _| seen.contains(path));
        found
    }
}

/// The snippets of the file at `path` as it is now; `None` if it is gone.
fn current(
    files: &mut HashMap<PathBuf, Read>,
    path: &Path,
    language: Option<&Language>,
    own: bool,
) -> Option<Result<Arc<Vec<Entry>>, Why>> {
    let stamp = Stamp::of(path)?;
    if let Some(read) = files.get(path).filter(|read| read.stamp == stamp) {
        return Some(read.entries.clone());
    }
    // The user may keep their files elsewhere and link them; a package has no reason to lead out of its folder.
    let links = if own { Links::Follow } else { Links::Refuse };
    let entries = small_file::read_to_string(path, MAX_FILE, links)
        .map_err(|error| Why::Io(Arc::new(error)))
        .and_then(|text| file::read(&text, language).map_err(|error| Why::Syntax(Arc::new(error))))
        .map(Arc::new);
    let answer = entries.clone();
    files.insert(path.to_path_buf(), Read { stamp, entries });
    Some(answer)
}

/// The snippet files `place` is or holds, by name, each with the language it is for; none where there is nothing.
fn snippet_files(place: &Path) -> io::Result<Vec<(PathBuf, Option<Language>)>> {
    let language = |path: &Path| file::language_of(&path.file_name()?.to_string_lossy());
    let folder = match std::fs::read_dir(place) {
        Ok(folder) => folder,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
            return Ok(language(place)
                .map(|of| (place.to_path_buf(), of))
                .into_iter()
                .collect());
        }
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in folder.take(MAX_FILES) {
        let path = entry?.path();
        if let Some(of) = language(&path) {
            files.push((path, of));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use ide_core::testing::scratch;

    use super::*;

    fn snippet(name: &str, body: &str) -> String {
        format!(r#"{{"{name}": {{"prefix": "p", "body": "{body}"}}}}"#)
    }

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn bodies(found: &Found) -> Vec<&str> {
        found.templates.iter().map(|t| t.body.as_str()).collect()
    }

    #[test]
    fn own_snippets_come_first_and_hide_installed_ones_of_the_same_name() {
        let dir = scratch("snippets-precedence");
        write(dir.join("own/rust.jsonc"), &snippet("Loop", "own"));
        write(dir.join("own/python.json"), &snippet("Other", "python"));
        write(dir.join("a/rust.json"), &snippet("Loop", "a"));
        write(dir.join("a/snippets.json"), &snippet("Every", "every"));
        write(dir.join("b/snippets/rust.json"), &snippet("Other", "b"));
        let sources = Sources {
            own: dir.join("own"),
            installed: vec![dir.join("a"), dir.join("b/snippets/rust.json"), dir.join("gone")],
        };
        let library = Library::default();
        let rust = library.find(&sources, &Language::named("rust"));
        assert_eq!(bodies(&rust), ["own", "every", "b"]);
        assert!(rust.problems.is_empty(), "{:?}", rust.problems);
        assert_eq!(bodies(&library.find(&sources, &Language::named("go"))), ["every"]);
    }

    #[test]
    fn a_changed_file_is_read_again_and_an_unchanged_one_is_not() {
        let dir = scratch("snippets-again");
        let path = dir.join("rust.json");
        write(path.clone(), &snippet("a", "one"));
        let sources = Sources {
            own: dir.to_path_buf(),
            installed: vec![],
        };
        let (library, rust) = (Library::default(), Language::named("rust"));
        let first = library.find(&sources, &rust);
        let again = library.find(&sources, &rust);
        assert!(Arc::ptr_eq(&first.templates[0], &again.templates[0]));
        write(dir.join("next"), &snippet("a", "two"));
        fs::rename(dir.join("next"), &path).unwrap();
        assert_eq!(bodies(&library.find(&sources, &rust)), ["two"]);
        fs::remove_file(&path).unwrap();
        assert!(library.find(&sources, &rust).templates.is_empty());
        assert!(library.files.lock().unwrap().is_empty());
    }

    #[test]
    fn a_broken_file_is_named_and_the_others_still_serve() {
        let dir = scratch("snippets-broken");
        write(dir.join("own/rust.json"), "{");
        write(dir.join("own/snippets.json"), &snippet("a", "a"));
        write(dir.join("elsewhere.json"), &snippet("b", "b"));
        fs::create_dir_all(dir.join("pack")).unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere.json"), dir.join("pack/rust.json")).unwrap();
        let sources = Sources {
            own: dir.join("own"),
            installed: vec![dir.join("pack")],
        };
        let found = Library::default().find(&sources, &Language::named("rust"));
        assert_eq!(bodies(&found), ["a"]);
        let problems: Vec<(bool, bool)> = found
            .problems
            .iter()
            .map(|p| (p.own, matches!(p.why, Why::Syntax(_))))
            .collect();
        assert_eq!(problems, [(true, true), (false, false)]);
    }
}

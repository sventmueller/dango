//! The Fig completion specs (MIT, E8): their static part, converted once by `xtask/specs` into `specs/fig.tsv`, which
//! the app ships among its resources. One line per spec, sorted by name; the file is mapped into memory on first use,
//! so a spec is found by bisecting the lines without reading the rest, and a spec is parsed the first time it is asked
//! for and kept.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::Deserialize;

/// The name of the specs file, among the app's resources and in the crate's `specs` folder.
pub const SPECS_FILE: &str = "fig.tsv";

/// Where `use_specs` said the specs are.
static GIVEN: OnceLock<PathBuf> = OnceLock::new();

/// Has the specs read from `path`, the app's copy among its resources, instead of the crate's own `specs` folder,
/// which tests and a program outside the bundle read. Only the first call counts, and only before the first lookup.
/// The file is mapped on the disk lane, so that the first key does not open it on the main thread.
pub fn use_specs(path: PathBuf) {
    let _ = GIVEN.set(path);
    let _ = term_base::lane::DISK.try_run(|| {
        specs();
    });
}

/// The file the specs are read from: the one given, else the crate's own.
fn source(given: Option<&Path>) -> PathBuf {
    given.map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("specs").join(SPECS_FILE),
        Path::to_path_buf,
    )
}

/// The specs, `name\tjson\n` per line, sorted by name; none when their file cannot be read.
fn specs() -> &'static [u8] {
    static SPECS: OnceLock<&'static [u8]> = OnceLock::new();
    SPECS.get_or_init(|| {
        let path = source(GIVEN.get().map(PathBuf::as_path));
        map(&path).unwrap_or_else(|error| {
            term_base::diag::report("reading the command specs", format!("{}: {error}", path.display()));
            &[]
        })
    })
}

/// The file at `path` mapped read-only for the rest of the process, so only the pages a lookup touches are read and
/// the kernel may drop them again, as it does with the program's own.
fn map(path: &Path) -> std::io::Result<&'static [u8]> {
    use std::os::fd::AsRawFd;
    let file = crate::disk::open(path)?;
    let length = usize::try_from(file.metadata()?.len()).map_err(std::io::Error::other)?;
    if length == 0 {
        return Ok(&[]);
    }
    // SAFETY: A private, read-only mapping of the whole of an open file; the mapping outlives the descriptor, which
    // closes when `file` is dropped.
    let mapped = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            length,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        )
    };
    if mapped == libc::MAP_FAILED {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: The mapping holds `length` readable bytes and is never unmapped, so the slice may live as long as the
    // process; its file, the resource of the signed bundle or the crate's own, is not written while a program runs.
    Ok(unsafe { std::slice::from_raw_parts(mapped.cast::<u8>(), length) })
}

/// A command, or a subcommand of one.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Spec {
    /// Its names; aliases after the first.
    pub name: Vec<String>,
    /// What it does, one line.
    pub description: Option<String>,
    /// Its subcommands.
    pub subcommands: Vec<Spec>,
    /// Its options.
    pub options: Vec<Opt>,
    /// Its positional arguments.
    pub args: Vec<Arg>,
    /// The spec that holds the rest of this subcommand.
    pub load_spec: Option<String>,
}

/// An option such as `-m` or `--message`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Opt {
    /// Its spellings.
    pub name: Vec<String>,
    /// What it does.
    pub description: Option<String>,
    /// The arguments it takes.
    pub args: Vec<Arg>,
    /// Whether subcommands take it too.
    pub is_persistent: bool,
    /// Whether it may be given more than once; Fig also writes a count here.
    pub is_repeatable: serde_json::Value,
    /// Whether its argument follows after `=` in the same word.
    pub requires_equals: bool,
    /// The same, as Fig writes it now: `true` for `=`, or the separator.
    pub requires_separator: serde_json::Value,
}

/// An argument of a command or an option.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Arg {
    /// What it is called, as shown while it is typed.
    pub name: Vec<String>,
    /// What it is.
    pub description: Option<String>,
    /// The values it may take.
    pub suggestions: Vec<Suggestion>,
    /// `filepaths` or `folders`: names in the folder complete it.
    pub template: Vec<String>,
    /// Whether it may be left out.
    pub is_optional: bool,
    /// Whether it takes any number of words.
    pub is_variadic: bool,
    /// Whether it is a command line of its own, as after `sudo`.
    pub is_command: bool,
    /// What computes its values in Fig, by the generator's name or script, for the dynamic sources.
    pub dynamic: Vec<String>,
}

/// A value an argument may take.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Suggestion {
    /// Its spellings.
    pub name: Vec<String>,
    /// What it means.
    pub description: Option<String>,
}

impl Opt {
    /// The separator between the option and its argument in one word, such as `=`.
    pub(crate) fn separator(&self) -> Option<String> {
        match &self.requires_separator {
            serde_json::Value::Bool(true) => Some("=".into()),
            serde_json::Value::String(s) => Some(s.clone()),
            _ => self.requires_equals.then(|| "=".into()),
        }
    }

    pub(crate) fn repeatable(&self) -> bool {
        match &self.is_repeatable {
            serde_json::Value::Bool(b) => *b,
            serde_json::Value::Number(_) => true,
            _ => false,
        }
    }
}

fn cache() -> &'static Mutex<HashMap<String, Option<Arc<Spec>>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<Spec>>>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// The spec named `name` if it was parsed already: what the instant stage may use within its 2 ms. `Some(None)`
/// when there is none.
pub(crate) fn cached(name: &str) -> Option<Option<Arc<Spec>>> {
    cache().lock().ok()?.get(name).cloned()
}

/// The spec named `name`, parsed now if it was not; the delayed stage's call, as a large spec takes milliseconds.
pub(crate) fn load(name: &str) -> Option<Arc<Spec>> {
    if let Some(known) = cached(name) {
        return known;
    }
    let spec = line(name)
        .and_then(|json| serde_json::from_str::<Spec>(json).ok())
        .map(Arc::new);
    if let Ok(mut cache) = cache().lock() {
        cache.insert(name.to_string(), spec.clone());
    }
    spec
}

/// Whether there is a spec for `name`, without parsing it.
pub(crate) fn exists(name: &str) -> bool {
    line(name).is_some()
}

/// The JSON of the spec `name`, found by bisecting the sorted lines.
fn line(name: &str) -> Option<&'static str> {
    line_in(specs(), name)
}

/// `line` in `specs`.
fn line_in<'a>(specs: &'a [u8], name: &str) -> Option<&'a str> {
    let (key, json, _) = entry_at(specs, first_not_below(specs, name.as_bytes()))?;
    (key == name.as_bytes())
        .then(|| std::str::from_utf8(json).ok())
        .flatten()
}

/// The names of the specs starting with `prefix`, at most `limit`, sorted; sub-specs such as `aws/s3` left out.
pub(crate) fn names_starting(prefix: &str, limit: usize) -> Vec<&'static str> {
    names_in(specs(), prefix, limit)
}

/// `names_starting` in `specs`.
fn names_in<'a>(specs: &'a [u8], prefix: &str, limit: usize) -> Vec<&'a str> {
    let prefix = prefix.as_bytes();
    let mut names = Vec::new();
    let mut at = first_not_below(specs, prefix);
    while names.len() < limit
        && let Some((key, _, end)) = entry_at(specs, at)
        && key.starts_with(prefix)
    {
        if !key.contains(&b'/')
            && let Ok(key) = std::str::from_utf8(key)
        {
            names.push(key);
        }
        at = end;
    }
    names
}

/// Where the first line whose name is not below `name` starts, else the end. Each step of the bisection reads only up
/// to the next line's start and its name, since a spec's line runs to hundreds of kilobytes and a lookup runs on the
/// main thread with each key.
fn first_not_below(specs: &[u8], name: &[u8]) -> usize {
    // Every line starting before `low` sorts below `name`, and the one sought starts at or before the first line
    // start from `high` on.
    let (mut low, mut high) = (0, specs.len());
    while low < high {
        let middle = low + (high - low) / 2;
        let start = next_line(specs, middle);
        if start < high && name_at(specs, start).is_some_and(|key| key < name) {
            low = start + 1;
        } else {
            high = middle;
        }
    }
    next_line(specs, low)
}

/// The start of the first line from `at` on.
fn next_line(specs: &[u8], at: usize) -> usize {
    if at == 0 || specs.get(at - 1) == Some(&b'\n') {
        return at.min(specs.len());
    }
    specs
        .get(at..)
        .and_then(|rest| memchr::memchr(b'\n', rest))
        .map_or(specs.len(), |newline| at + newline + 1)
}

/// The name of the line starting at `at`.
fn name_at(specs: &[u8], at: usize) -> Option<&[u8]> {
    let rest = specs.get(at..)?;
    let tab = memchr::memchr2(b'\t', b'\n', rest)?;
    (rest[tab] == b'\t').then(|| &rest[..tab])
}

/// The name and JSON of the line starting at `at`, and where the next begins.
fn entry_at(specs: &[u8], at: usize) -> Option<(&[u8], &[u8], usize)> {
    let rest = specs.get(at..)?;
    let end = memchr::memchr(b'\n', rest).map_or(specs.len(), |newline| at + newline + 1);
    let line = specs[at..end].strip_suffix(b"\n").unwrap_or(&specs[at..end]);
    let tab = memchr::memchr(b'\t', line)?;
    Some((&line[..tab], &line[tab + 1..], end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_are_found_by_name_and_prefix() {
        let git = load("git").expect("git has a spec");
        assert!(git.subcommands.iter().any(|sub| sub.name.iter().any(|n| n == "commit")));
        assert!(load("no-such-command-here").is_none());
        assert!(exists("cargo") && exists("act") && !exists("zzzz-none"));
        assert!(names_starting("gi", 50).contains(&"git"));
        assert!(names_starting("aws", 50).iter().all(|name| !name.contains('/')));
        let first = entry_at(specs(), 0).map(|(name, _, _)| name).unwrap_or_default();
        assert!(
            exists(std::str::from_utf8(first).unwrap()),
            "the first line is found too"
        );
    }

    #[test]
    fn the_bisection_finds_what_reading_every_line_finds() {
        let specs = specs();
        let names: Vec<&str> = std::str::from_utf8(specs)
            .unwrap()
            .lines()
            .filter_map(|line| line.split_once('\t').map(|(name, _)| name))
            .collect();
        for (at, name) in names.iter().enumerate() {
            assert!(line_in(specs, name).is_some(), "{name} is found");
            let between = format!("{name}\u{1}");
            assert_eq!(line_in(specs, &between), None, "{between:?} is no spec");
            let after = names.get(at + 1).copied();
            let start = first_not_below(specs, between.as_bytes());
            assert_eq!(entry_at(specs, start).map(|(key, _, _)| key), after.map(str::as_bytes));
        }
        for prefix in ["", "a", "aw", "aws", "gi", "x", "zz", "~"] {
            let scanned: Vec<&str> = names
                .iter()
                .copied()
                .filter(|name| name.starts_with(prefix) && !name.contains('/'))
                .take(50)
                .collect();
            assert_eq!(names_in(specs, prefix, 50), scanned, "names starting {prefix:?}");
        }
        assert_eq!(line_in(b"", "git"), None);
        assert_eq!(
            line_in(b"a\t1\nb\t2", "b"),
            Some("2"),
            "a last line without its newline"
        );
    }

    #[test]
    fn every_line_is_a_spec_in_order() {
        let mut previous = "";
        for line in std::str::from_utf8(specs()).unwrap().lines() {
            let (name, json) = line.split_once('\t').expect("name and JSON");
            assert!(name > previous, "{name} after {previous}");
            assert!(serde_json::from_str::<Spec>(json).is_ok(), "{name} parses");
            previous = name;
        }
    }

    /// The app hands over its resources' copy, which the bundle step puts there under `SPECS_FILE`; without it the
    /// crate's own is read.
    #[test]
    fn the_specs_are_read_from_the_path_given_else_from_the_crate() {
        let own = source(None);
        assert_eq!(own.file_name().and_then(|name| name.to_str()), Some(SPECS_FILE));
        assert!(own.is_file(), "{}", own.display());
        let resources = std::env::temp_dir().join(format!("term-suggest-resources-{}", std::process::id()));
        std::fs::create_dir_all(&resources).unwrap();
        let bundled = resources.join(SPECS_FILE);
        std::fs::copy(&own, &bundled).unwrap();
        assert_eq!(source(Some(&bundled)), bundled);
        let mapped = map(&bundled).unwrap();
        std::fs::remove_dir_all(&resources).unwrap();
        let git = line_in(mapped, "git").expect("the bundled copy has git");
        assert!(serde_json::from_str::<Spec>(git).is_ok());
        assert_eq!(names_in(mapped, "gi", 50), names_starting("gi", 50));
        assert!(
            map(&resources.join(SPECS_FILE)).is_err(),
            "a missing file reads as an error"
        );
    }
}

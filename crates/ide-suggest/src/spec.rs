//! The Fig completion specs (MIT, E8): their static part, converted once by `xtask/specs` into `specs/fig.specs`,
//! which the app ships among its resources. The file holds an index sorted by name and then each spec's JSON packed on
//! its own with LZFSE; it is mapped into memory on first use, so a spec is found by bisecting the index, and only the
//! spec asked for is unpacked and parsed, the first time it is asked for. The most recently used ones are kept.
//!
//! The file: `FIGSPEC\x01`, the number of specs as a `u32`, one record per spec of five `u32` (where its name starts,
//! the name's length, where its packed JSON starts, the packed length and the unpacked length; offsets from the
//! file's start, all little-endian), then the names and then the packed JSON. A spec whose packed length equals its
//! unpacked one is stored as it is.

use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use ide_core::LockRepairing;
use serde::Deserialize;

/// The name of the specs file, among the app's resources and in the crate's `specs` folder.
pub const SPECS_FILE: &str = "fig.specs";

/// The first bytes of the specs file; the last one counts the format's versions.
const MAGIC: &[u8; 8] = b"FIGSPEC\x01";

/// The bytes of a record of the index.
const RECORD: usize = 20;

/// `COMPRESSION_LZFSE` of `<compression.h>`.
const LZFSE: c_int = 0x801;

/// How many parsed specs the cache keeps; a large one takes megabytes once parsed.
const KEPT_SPECS: usize = 64;

#[link(name = "compression")]
unsafe extern "C" {
    fn compression_decode_buffer(
        dst: *mut u8,
        dst_size: usize,
        src: *const u8,
        src_size: usize,
        scratch: *mut c_void,
        algorithm: c_int,
    ) -> usize;
}

/// Where `use_specs` said the specs are.
static GIVEN: OnceLock<PathBuf> = OnceLock::new();

/// Has the specs read from `path`, the app's copy among its resources, instead of the crate's own `specs` folder,
/// which tests and a program outside the bundle read. Only the first call counts, and only before the first lookup.
/// The file is mapped on the disk lane, so that the first key does not open it on the main thread.
pub fn use_specs(path: PathBuf) {
    let _ = GIVEN.set(path);
    let _ = ide_core::lane::DISK.try_run(|| {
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

/// The specs file as the module's documentation describes it; empty when it cannot be read.
fn specs() -> &'static [u8] {
    static SPECS: OnceLock<&'static [u8]> = OnceLock::new();
    SPECS.get_or_init(|| {
        let given = GIVEN.get().map(PathBuf::as_path);
        let path = source(given);
        let loaded = match given {
            Some(bundled) => map(bundled),
            None => read(&path),
        };
        loaded.unwrap_or_else(|error| {
            ide_core::diag::report("reading the command specs", format!("{}: {error}", path.display()));
            &[]
        })
    })
}

/// The file at `path` read whole and kept for the rest of the process: the crate's own copy, which a build may
/// rewrite while a program runs and which, mapped, would then end the program with a bus error.
fn read(path: &Path) -> std::io::Result<&'static [u8]> {
    use std::io::Read;
    let mut bytes = Vec::new();
    crate::disk::open(path)?.read_to_end(&mut bytes)?;
    Ok(Box::leak(bytes.into_boxed_slice()))
}

/// The file at `path`, the signed bundle's resource, mapped read-only for the rest of the process, so only the pages
/// a lookup touches are read and the kernel may drop them again, as it does with the program's own.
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
    // process; its file, the resource of the signed bundle, is not written while the app runs.
    Ok(unsafe { std::slice::from_raw_parts(mapped.cast::<u8>(), length) })
}

/// A spec's record in the index.
struct Entry<'a> {
    name: &'a [u8],
    packed: &'a [u8],
    length: usize,
}

/// How many specs `specs` holds; none when it is no specs file or its index runs past its end.
fn count(specs: &[u8]) -> usize {
    let Some((count, index)) = specs.strip_prefix(MAGIC).and_then(<[u8]>::split_first_chunk::<4>) else {
        return 0;
    };
    let count = usize::try_from(u32::from_le_bytes(*count)).unwrap_or(0);
    if count.checked_mul(RECORD).is_some_and(|bytes| bytes <= index.len()) {
        count
    } else {
        0
    }
}

/// The record `at` of the index; none past its end or when it points past the file.
fn entry(specs: &[u8], at: usize) -> Option<Entry<'_>> {
    if at >= count(specs) {
        return None;
    }
    let start = MAGIC.len() + 4 + at.checked_mul(RECORD)?;
    let record = specs.get(start..start.checked_add(RECORD)?)?;
    let number = |field: usize| -> Option<usize> {
        let bytes = record.get(field * 4..field * 4 + 4)?.try_into().ok()?;
        usize::try_from(u32::from_le_bytes(bytes)).ok()
    };
    let (name, name_length) = (number(0)?, number(1)?);
    let (packed, packed_length) = (number(2)?, number(3)?);
    Some(Entry {
        name: specs.get(name..name.checked_add(name_length)?)?,
        packed: specs.get(packed..packed.checked_add(packed_length)?)?,
        length: number(4)?,
    })
}

/// The JSON of `entry`, unpacked; none when its stream does not give exactly its length.
fn unpack(entry: &Entry<'_>) -> Option<Vec<u8>> {
    if entry.packed.len() == entry.length {
        return Some(entry.packed.to_vec());
    }
    // The decoder stops at the end of the buffer without saying so; a byte to spare shows a stream that holds more.
    let mut bytes = vec![0; entry.length.checked_add(1)?];
    // SAFETY: Both buffers are valid for the lengths given; without a scratch buffer the library allocates its own.
    let written = unsafe {
        compression_decode_buffer(
            bytes.as_mut_ptr(),
            bytes.len(),
            entry.packed.as_ptr(),
            entry.packed.len(),
            std::ptr::null_mut(),
            LZFSE,
        )
    };
    (written == entry.length).then(|| {
        bytes.truncate(entry.length);
        bytes
    })
}

/// A command, or a subcommand of one.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Spec {
    /// Its names; aliases after the first.
    pub name: Vec<String>,
    /// What it does, one line.
    pub description: Option<String>,
    pub subcommands: Vec<Spec>,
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

/// The parsed specs, at most `KEPT_SPECS`, each with when it was last asked for; `None` for a spec of the index that
/// does not parse. A name without a spec is not kept, as the index tells that as fast.
#[derive(Default)]
struct Cache {
    specs: HashMap<String, (Option<Arc<Spec>>, u64)>,
    clock: u64,
}

impl Cache {
    fn get(&mut self, name: &str) -> Option<Option<Arc<Spec>>> {
        self.clock += 1;
        let (spec, used) = self.specs.get_mut(name)?;
        *used = self.clock;
        Some(spec.clone())
    }

    fn insert(&mut self, name: &str, spec: Option<Arc<Spec>>) {
        if self.specs.len() >= KEPT_SPECS
            && !self.specs.contains_key(name)
            && let Some(oldest) = self
                .specs
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(name, _)| name.clone())
        {
            self.specs.remove(&oldest);
        }
        self.clock += 1;
        self.specs.insert(name.to_string(), (spec, self.clock));
    }
}

/// What a report of the cache of parsed specs calls it.
const PARSED: &str = "the parsed command specs";

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// The spec named `name` if it was parsed already: what the instant stage may use within its 2 ms. `Some(None)`
/// when its spec does not parse; `None` also for a name without a spec, which `exists` tells.
pub(crate) fn cached(name: &str) -> Option<Option<Arc<Spec>>> {
    cache().lock_or_reset(PARSED).get(name)
}

/// The spec named `name`, unpacked and parsed now if it was not; the delayed stage's call, as a large spec takes
/// milliseconds.
pub(crate) fn load(name: &str) -> Option<Arc<Spec>> {
    if let Some(known) = cached(name) {
        return known;
    }
    let entry = found(specs(), name)?;
    let spec = match unpack(&entry).map(|json| serde_json::from_slice::<Spec>(&json)) {
        Some(Ok(spec)) => Some(Arc::new(spec)),
        Some(Err(error)) => {
            ide_core::diag::report("reading a command spec", format_args!("{name}: {error}"));
            None
        }
        None => {
            ide_core::diag::report("reading a command spec", format_args!("{name}: it does not unpack"));
            None
        }
    };
    cache().lock_or_reset(PARSED).insert(name, spec.clone());
    spec
}

/// Whether there is a spec for `name`, without unpacking it.
pub(crate) fn exists(name: &str) -> bool {
    found(specs(), name).is_some()
}

/// The record of the spec `name` in `specs`, found by bisecting the index.
fn found<'a>(specs: &'a [u8], name: &str) -> Option<Entry<'a>> {
    entry(specs, first_not_below(specs, name.as_bytes())).filter(|entry| entry.name == name.as_bytes())
}

#[cfg(test)]
fn json_in(specs: &[u8], name: &str) -> Option<String> {
    String::from_utf8(unpack(&found(specs, name)?)?).ok()
}

/// The names of the specs starting with `prefix`, at most `limit`, sorted; sub-specs such as `aws/s3` left out.
pub(crate) fn names_starting(prefix: &str, limit: usize) -> Vec<&'static str> {
    names_in(specs(), prefix, limit)
}

fn names_in<'a>(specs: &'a [u8], prefix: &str, limit: usize) -> Vec<&'a str> {
    let prefix = prefix.as_bytes();
    let mut names = Vec::new();
    let mut at = first_not_below(specs, prefix);
    while names.len() < limit
        && let Some(entry) = entry(specs, at)
        && entry.name.starts_with(prefix)
    {
        if !entry.name.contains(&b'/')
            && let Ok(name) = std::str::from_utf8(entry.name)
        {
            names.push(name);
        }
        at += 1;
    }
    names
}

/// The first record of the index whose name is not below `name`, else the number of records.
fn first_not_below(specs: &[u8], name: &[u8]) -> usize {
    let (mut low, mut high) = (0, count(specs));
    while low < high {
        let middle = low + (high - low) / 2;
        if entry(specs, middle).is_some_and(|entry| entry.name < name) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "compression")]
    unsafe extern "C" {
        fn compression_encode_buffer(
            dst: *mut u8,
            dst_size: usize,
            src: *const u8,
            src_size: usize,
            scratch: *mut c_void,
            algorithm: c_int,
        ) -> usize;
    }

    /// `specs`, sorted, as `xtask/specs` writes them.
    fn pack(specs: &[(&str, &str)]) -> Vec<u8> {
        let names: usize = specs.iter().map(|(name, _)| name.len()).sum();
        let mut name_at = MAGIC.len() + 4 + specs.len() * RECORD;
        let mut data_at = name_at + names;
        let (mut index, mut data) = (Vec::new(), Vec::new());
        for (name, json) in specs {
            let mut stream = vec![0; json.len()];
            // SAFETY: Both buffers are valid for the lengths given; the library allocates its own scratch buffer.
            let written = unsafe {
                compression_encode_buffer(
                    stream.as_mut_ptr(),
                    stream.len(),
                    json.as_ptr(),
                    json.len(),
                    std::ptr::null_mut(),
                    LZFSE,
                )
            };
            stream.truncate(written);
            let packed = if written == 0 || written >= json.len() {
                json.as_bytes().to_vec()
            } else {
                stream
            };
            for number in [name_at, name.len(), data_at, packed.len(), json.len()] {
                index.extend(u32::try_from(number).unwrap().to_le_bytes());
            }
            name_at += name.len();
            data_at += packed.len();
            data.extend(packed);
        }
        let mut file = MAGIC.to_vec();
        file.extend(u32::try_from(specs.len()).unwrap().to_le_bytes());
        file.extend(index);
        specs.iter().for_each(|(name, _)| file.extend(name.as_bytes()));
        file.extend(data);
        file
    }

    fn all_names(specs: &[u8]) -> Vec<&str> {
        (0..count(specs))
            .map(|at| std::str::from_utf8(entry(specs, at).unwrap().name).unwrap())
            .collect()
    }

    #[test]
    fn specs_are_found_by_name_and_prefix() {
        let git = load("git").expect("git has a spec");
        assert!(git.subcommands.iter().any(|sub| sub.name.iter().any(|n| n == "commit")));
        assert!(load("no-such-command-here").is_none());
        assert!(exists("cargo") && exists("act") && !exists("zzzz-none"));
        assert!(names_starting("gi", 50).contains(&"git"));
        assert!(names_starting("aws", 50).iter().all(|name| !name.contains('/')));
        let first = all_names(specs())[0];
        assert!(exists(first), "the first spec is found too");
    }

    #[test]
    fn the_bisection_finds_what_reading_every_record_finds() {
        let specs = specs();
        let names = all_names(specs);
        assert!(names.len() > 700, "{} specs", names.len());
        for (at, name) in names.iter().enumerate() {
            assert!(found(specs, name).is_some(), "{name} is found");
            let between = format!("{name}\u{1}");
            assert!(found(specs, &between).is_none(), "{between:?} is no spec");
            assert_eq!(first_not_below(specs, between.as_bytes()), at + 1);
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
    }

    #[test]
    fn a_spec_is_unpacked_alone_and_a_broken_file_finds_none() {
        let git = r#"{"name":["git"],"description":"the stupid content tracker","subcommands":[{"name":["commit"]}"#;
        let long = format!("{git}{}]}}", r#",{"name":["x"]}"#.repeat(200));
        let file = pack(&[("a", "1"), ("git", &long)]);
        assert_eq!(json_in(&file, "a").as_deref(), Some("1"), "kept as it is");
        assert!(entry(&file, 1).unwrap().packed.len() < long.len(), "packed");
        assert_eq!(json_in(&file, "git"), Some(long));
        assert_eq!(json_in(&file, "b"), None);
        assert_eq!(json_in(b"", "git"), None);
        assert_eq!(json_in(b"a\t1\n", "a"), None, "the old lines are no specs file");
        assert_eq!(count(&file[..30]), 0, "an index past the end");
        let mut cut = file.clone();
        cut.truncate(file.len() - 1);
        assert_eq!(json_in(&cut, "git"), None, "a spec past the end");
    }

    #[test]
    fn every_spec_parses_in_order() {
        let specs = specs();
        let mut previous = "";
        for name in all_names(specs) {
            assert!(name > previous, "{name} after {previous}");
            let json = unpack(&found(specs, name).unwrap()).expect("unpacks");
            assert!(serde_json::from_slice::<Spec>(&json).is_ok(), "{name} parses");
            previous = name;
        }
    }

    #[test]
    fn the_cache_keeps_neither_unknown_names_nor_more_than_its_specs() {
        for at in 0..100 {
            assert!(load(&format!("no-such-command-{at}")).is_none());
        }
        let names = all_names(specs());
        for name in names.iter().take(KEPT_SPECS + 10) {
            load(name);
        }
        let cache = cache().lock().unwrap();
        assert!(cache.specs.len() <= KEPT_SPECS, "{} kept", cache.specs.len());
        assert!(!cache.specs.keys().any(|name| name.starts_with("no-such-command")));
        drop(cache);
        let mut lru = Cache::default();
        for name in names.iter().take(KEPT_SPECS) {
            lru.insert(name, None);
        }
        assert!(lru.get(names[0]).is_some());
        lru.insert("one more", None);
        assert!(lru.get(names[0]).is_some(), "the one asked for last stays");
        assert!(lru.get(names[1]).is_none(), "the one unused longest goes");
    }

    /// The app hands over its resources' copy, which the bundle step puts there under `SPECS_FILE`; without it the
    /// crate's own is read.
    #[test]
    fn the_specs_are_read_from_the_path_given_else_from_the_crate() {
        let own = source(None);
        assert_eq!(own.file_name().and_then(|name| name.to_str()), Some(SPECS_FILE));
        assert!(own.is_file(), "{}", own.display());
        assert!(
            json_in(read(&own).unwrap(), "git").is_some(),
            "the crate's own copy is read whole"
        );
        let resources = std::env::temp_dir().join(format!("term-suggest-resources-{}", std::process::id()));
        std::fs::create_dir_all(&resources).unwrap();
        let bundled = resources.join(SPECS_FILE);
        std::fs::copy(&own, &bundled).unwrap();
        assert_eq!(source(Some(&bundled)), bundled);
        let mapped = map(&bundled).unwrap();
        std::fs::remove_dir_all(&resources).unwrap();
        let git = json_in(mapped, "git").expect("the bundled copy has git");
        assert!(serde_json::from_str::<Spec>(&git).is_ok());
        assert_eq!(names_in(mapped, "gi", 50), names_starting("gi", 50));
        assert!(
            map(&resources.join(SPECS_FILE)).is_err(),
            "a missing file reads as an error"
        );
    }
}

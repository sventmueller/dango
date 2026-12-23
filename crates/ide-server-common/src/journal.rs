//! The files the server keeps what it took in (E416, E424). A file holds a JSON array of everything as it stood once,
//! and beside it lie one or two logs of what changed since, one change per line, so that keeping a change costs no more
//! than the change. A file that could not be read is never taken for an empty one (C25, F20).

use std::io;
use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// What a kept file holds one of.
pub trait Record: Serialize + DeserializeOwned {
    /// What it is known by; of two records with one key the later one counts.
    fn key(&self) -> &str;
}

/// One line of a log.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line<T> {
    /// The record as it is now.
    Put(T),
    /// The record with this key is forgotten.
    Drop(String),
}

/// The line that keeps `record`, or without one that `key` is forgotten.
pub(crate) fn line<T: Record>(key: &str, record: Option<T>) -> serde_json::Result<Vec<u8>> {
    let line = record.map_or_else(|| Line::Drop(key.to_owned()), Line::Put);
    let mut bytes = serde_json::to_vec(&line)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// What reading a kept file found.
#[derive(Debug)]
pub enum Read<T> {
    /// There is no file yet, or a power loss left it empty.
    Missing,
    Held(T),
    /// It holds something else, a copy of which was kept beside it; what it held is lost.
    Damaged,
    /// It could not be read now, so what it holds is unknown and it must not be written over.
    Unreadable,
}

/// Reads the kept file `file`, without its logs.
pub fn read<T: DeserializeOwned>(file: &Path) -> Read<T> {
    match atomic_write::read_json(file) {
        Ok(None) => Read::Missing,
        Ok(Some(value)) => Read::Held(value),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            ide_core::diag::report("server", format!("a kept file was damaged: {error}"));
            Read::Damaged
        }
        Err(error) => {
            ide_core::diag::report("server", format!("a kept file could not be read: {error}"));
            Read::Unreadable
        }
    }
}

/// What loading the calls a kept file and its logs hold found.
#[derive(Debug, PartialEq)]
pub enum Loaded<T> {
    Known {
        held: Vec<T>,
        /// When they were last found damaged, in milliseconds since 1970: a call from before it that they do not hold
        /// may have run (E476).
        unsure: Option<f64>,
    },
    /// What they hold, or since when they may lack calls, could not be read or noted now: they must not be written over.
    Unreadable,
}

/// Loads the calls kept in `file` and its logs at `now`, each remembered for `lifetime`, both in milliseconds. A damaged
/// file is set aside, and the time of it is on the disk before this returns, so a later run of the server still knows it.
pub fn load<T: Record>(file: &Path, now: f64, lifetime: f64) -> Loaded<T> {
    let (mut held, mut damaged) = match read::<Vec<T>>(file) {
        Read::Held(held) => (held, false),
        Read::Missing => (Vec::new(), file.exists()),
        Read::Damaged => (Vec::new(), true),
        Read::Unreadable => return Loaded::Unreadable,
    };
    for log in logs_of(file) {
        match replay(&log, &mut held) {
            Ok(whole) => damaged |= !whole,
            Err(error) => {
                ide_core::diag::report("server", format!("the log of a kept file could not be read: {error}"));
                return Loaded::Unreadable;
            }
        }
    }
    let note = unsure_note(file);
    if damaged {
        if let Err(error) = atomic_write::write_json(&note, &now) {
            ide_core::diag::report("server", format!("the damage of a kept file was not noted: {error}"));
            return Loaded::Unreadable;
        }
        return Loaded::Known {
            held,
            unsure: Some(now),
        };
    }
    let unsure = match read::<f64>(&note) {
        Read::Held(at) => Some(at),
        Read::Missing if !note.exists() => None,
        Read::Missing | Read::Damaged => Some(now),
        Read::Unreadable => return Loaded::Unreadable,
    };
    Loaded::Known {
        held,
        unsure: unsure.filter(|at| now - at <= lifetime),
    }
}

/// Applies the changes `log` holds to `held`; whether it was whole, of a damaged one a copy is kept. A last line that does
/// not read is one a crash cut off, whose change nobody was told is kept.
fn replay<T: Record>(log: &Path, held: &mut Vec<T>) -> io::Result<bool> {
    let Some(bytes) = atomic_write::read(log)? else {
        return Ok(true);
    };
    let mut places: std::collections::HashMap<String, usize> = (held.iter().enumerate())
        .map(|(at, record)| (record.key().to_owned(), at))
        .collect();
    let mut slots: Vec<Option<T>> = std::mem::take(held).into_iter().map(Some).collect();
    let mut lines = bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .peekable();
    let mut whole = true;
    while let Some(line) = lines.next() {
        match serde_json::from_slice::<Line<T>>(line) {
            Ok(Line::Put(record)) => {
                let at = *places.entry(record.key().to_owned()).or_insert(slots.len());
                match slots.get_mut(at) {
                    Some(slot) => *slot = Some(record),
                    None => slots.push(Some(record)),
                }
            }
            Ok(Line::Drop(key)) => {
                if let Some(slot) = places.get(&key).and_then(|at| slots.get_mut(*at)) {
                    *slot = None;
                }
            }
            Err(error) if lines.peek().is_some() => {
                ide_core::diag::report("server", format!("the log of a kept file was damaged: {error}"));
                whole = false;
            }
            Err(_) => {}
        }
    }
    held.extend(slots.into_iter().flatten());
    if !whole {
        let bad = atomic_write::bad_copy(log);
        if let Err(error) = atomic_write::write(&bad, &bytes) {
            ide_core::diag::report("server", format!("no copy of a damaged log could be kept: {error}"));
        }
    }
    Ok(whole)
}

/// The logs of `file` in the order they were written: the one a new state of the file takes in, there only until it is
/// written, and the one that grows.
pub fn logs_of(file: &Path) -> [PathBuf; 2] {
    [beside(file, ".log.old"), beside(file, ".log")]
}

/// The file beside `file` that keeps when it was found damaged.
pub fn unsure_note(file: &Path) -> PathBuf {
    beside(file, ".unsure")
}

fn beside(file: &Path, ending: &str) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(ending);
    file.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Pair(String, u8);

    impl Record for Pair {
        fn key(&self) -> &str {
            &self.0
        }
    }

    fn pair(key: &str, value: u8) -> Pair {
        Pair(key.to_owned(), value)
    }

    fn put(key: &str, value: u8) -> Vec<u8> {
        line(key, Some(pair(key, value))).unwrap()
    }

    #[test]
    fn a_damaged_or_unreadable_file_is_told_apart_from_a_missing_one() {
        let scratch = ide_core::testing::Scratch::new("server-journal");
        let file = scratch.path().join("kept.json");
        assert!(matches!(read::<Vec<u8>>(&file), Read::Missing));
        std::fs::write(&file, b"[2]").unwrap();
        assert!(matches!(read::<Vec<u8>>(&file), Read::Held(kept) if kept == [2]));
        std::fs::write(&file, b"{damaged").unwrap();
        assert!(matches!(read::<Vec<u8>>(&file), Read::Damaged));
        let folder = scratch.path().join("a-folder.json");
        std::fs::create_dir(&folder).unwrap();
        assert!(matches!(read::<Vec<u8>>(&folder), Read::Unreadable));
    }

    #[test]
    fn the_logs_change_what_the_file_holds_in_their_order() {
        let scratch = ide_core::testing::Scratch::new("server-journal-logs");
        let file = scratch.path().join("kept.json");
        let [old, log] = logs_of(&file);
        std::fs::write(&file, br#"[["a",1],["b",1]]"#).unwrap();
        std::fs::write(&old, [put("a", 2), put("c", 1)].concat()).unwrap();
        let dropped = line::<Pair>("b", None).unwrap();
        std::fs::write(&log, [put("a", 3), dropped.clone(), put("d", 1), put("d", 2)].concat()).unwrap();
        let held = |held| Loaded::Known { held, unsure: None };
        let all = vec![pair("a", 3), pair("c", 1), pair("d", 2)];
        assert_eq!(load(&file, 5.0, 100.0), held(all.clone()));

        // As after a crash between the new state of the file and the end of its log.
        std::fs::write(&file, serde_json::to_vec(&all).unwrap()).unwrap();
        assert_eq!(load(&file, 5.0, 100.0), held(all.clone()), "the same once more");

        let whole = std::fs::read(&log).unwrap();
        std::fs::write(&log, [whole.as_slice(), br#"{"put":["e","#].concat()).unwrap();
        assert_eq!(
            load(&file, 5.0, 100.0),
            held(all.clone()),
            "a crash cut the last line off"
        );
        std::fs::write(&log, [whole.as_slice(), &[0; 40]].concat()).unwrap();
        assert_eq!(load(&file, 5.0, 100.0), held(all.clone()), "or left it empty");

        std::fs::write(&log, [b"{damaged\n".as_slice(), &whole].concat()).unwrap();
        let damaged = Loaded::Known {
            held: all,
            unsure: Some(5.0),
        };
        assert_eq!(load(&file, 5.0, 100.0), damaged, "what else it held may have run");
        assert!(atomic_write::bad_copy(&log).exists());

        std::fs::remove_file(&log).unwrap();
        std::fs::create_dir(&log).unwrap();
        assert_eq!(load::<Pair>(&file, 5.0, 100.0), Loaded::Unreadable);
    }

    #[test]
    fn the_time_of_a_damage_outlives_the_file_written_over_it_until_its_calls_expired() {
        let scratch = ide_core::testing::Scratch::new("server-journal-unsure");
        let file = scratch.path().join("kept.json");
        let found = |now: f64| match load::<Pair>(&file, now, 100.0) {
            Loaded::Known { held, unsure } => Some((held.len(), unsure)),
            Loaded::Unreadable => None,
        };
        assert_eq!(found(5.0), Some((0, None)), "no file yet");
        std::fs::write(&file, b"{damaged").unwrap();
        assert_eq!(found(10.0), Some((0, Some(10.0))));
        std::fs::write(&file, br#"[["a",1]]"#).unwrap();
        assert_eq!(found(20.0), Some((1, Some(10.0))), "a later run knows it");
        assert_eq!(found(111.0), Some((1, None)), "no call from then can come");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(found(120.0), Some((0, Some(120.0))), "a torn file lost its calls");

        std::fs::remove_file(unsure_note(&file)).unwrap();
        std::fs::create_dir(unsure_note(&file)).unwrap();
        assert_eq!(found(130.0), None, "a damage that cannot be noted is not written over");
        assert!(std::fs::read(&file).unwrap().is_empty());
    }
}

//! Whether Claude Code's records name a prompt (E474). That one does not is proof only where every record is whole: a
//! prompt taken for never arrived goes again.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

/// How far a file's time may lie before the clock's, as file systems round it.
const CLOCKS: Duration = Duration::from_secs(2);

/// What a transcript tells of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Named,
    /// The whole transcript does not name it.
    Absent,
    /// It is empty or damaged, or the message only waited in Claude Code's own queue.
    Unsure,
}

pub(crate) fn transcript_in(config: &Path, cwd: &Path, session: &str) -> Option<PathBuf> {
    if session.contains('/') {
        return None;
    }
    let path = config
        .join("projects")
        .join(ide_claude::history::project_folder(cwd))
        .join(format!("{session}.jsonl"));
    path.is_file().then_some(path)
}

/// Whether a transcript of the folder names the message `id`; `None` when nothing proves either, also because one could
/// not be read, which is reported.
pub(crate) fn find(config: &Path, cwd: &Path, session: &str, id: &str, since: SystemTime) -> Option<bool> {
    let folder = config.join("projects").join(ide_claude::history::project_folder(cwd));
    let saved = transcript_in(config, cwd, session);
    let found = search(&folder, saved.as_deref(), id, since);
    ide_core::diag::unless_missing("looking for a prompt in Claude Code's transcripts", &folder, found).flatten()
}

fn search(folder: &Path, saved: Option<&Path>, id: &str, since: SystemTime) -> std::io::Result<Option<bool>> {
    let mut sure = match saved {
        Some(saved) => match told(saved, id)? {
            Told::Named => return Ok(Some(true)),
            told => told == Told::Absent,
        },
        None => false,
    };
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let branch = path.extension().is_some_and(|kind| kind == "jsonl") && Some(&*path) != saved;
        if branch && path.metadata()?.modified()? + CLOCKS >= since {
            match told(&path, id)? {
                Told::Named => return Ok(Some(true)),
                Told::Absent => {}
                Told::Unsure => sure = false,
            }
        }
    }
    Ok(sure.then_some(false))
}

/// What the transcript at `path` tells of the message `id`, read line by line as it may be large.
fn told(path: &Path, id: &str) -> std::io::Result<Told> {
    let mut lines = BufReader::new(std::fs::File::open(path)?);
    let (mut line, mut records, mut whole) = (Vec::new(), 0_usize, true);
    loop {
        line.clear();
        if lines.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        records += 1;
        if !line.windows(id.len()).any(|window| window == id.as_bytes()) {
            whole &= serde_json::from_slice::<Skipped>(&line).is_ok();
            continue;
        }
        match serde_json::from_slice::<Value>(&line) {
            Ok(record) if !is_named(&record, id) => {}
            Ok(record) if record["type"] != "queue-operation" => return Ok(Told::Named),
            _ => whole = false,
        }
    }
    Ok(if whole && records > 0 {
        Told::Absent
    } else {
        Told::Unsure
    })
}

type Skipped = std::collections::HashMap<String, serde::de::IgnoredAny>;

/// Whether a field of `value` is `id`: a prompt that began a turn is a record's `uuid`, one that joined a turn the
/// `source_uuid` of an attachment.
fn is_named(value: &Value, id: &str) -> bool {
    match value {
        Value::String(text) => text == id,
        Value::Array(values) => values.iter().any(|value| is_named(value, id)),
        Value::Object(fields) => fields.values().any(|value| is_named(value, id)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_tells_whether_a_prompt_arrived_also_in_a_branch_and_nothing_without_a_whole_one() {
        let dir = ide_core::testing::scratch("recorded-prompt");
        let cwd = Path::new("/work/recorded");
        let folder = dir
            .path()
            .join("projects")
            .join(ide_claude::history::project_folder(cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let main = |text: &str| std::fs::write(folder.join("main.jsonl"), text).unwrap();
        let since = |id: &str, since: SystemTime| find(&dir, cwd, "main", id, since);
        let recorded = |id: &str| since(id, SystemTime::UNIX_EPOCH);
        assert_eq!(recorded("u-1"), None, "no record, so nothing can be told");
        main("");
        assert_eq!(recorded("u-1"), None, "an empty one lost what it held");
        let first = r#"{"type":"user","uuid":"u-1"}"#;
        main(&format!("{first}\n{{\"type\":\"assistant\",\"uuid\":\"a\"}}\n"));
        assert_eq!(recorded("u-1"), Some(true));
        assert_eq!(recorded("u-2"), Some(false));
        main(&format!("{first}\n{{\"type\":\"user\",\"uu"));
        assert_eq!(recorded("u-1"), Some(true));
        assert_eq!(recorded("u-2"), None, "its last record was cut off");
        main(&format!("{first}\n{{\"uuid\":\"u-2\""));
        assert_eq!(recorded("u-2"), None, "a torn record names nothing");
        main(&format!("{first}\n{{\"content\":\"it said u-2 there\"}}\n"));
        assert_eq!(recorded("u-2"), Some(false), "only a field of its own names it");
        main(r#"{"type":"attachment","attachment":{"type":"queued_command","source_uuid":"u-2"}}"#);
        assert_eq!(recorded("u-2"), Some(true), "it joined a turn");
        main(r#"{"type":"queue-operation","operation":"enqueue","commandUuid":"u-2"}"#);
        assert_eq!(recorded("u-2"), None, "it waited in Claude Code's queue");

        main(first);
        let branch = folder.join("branch.jsonl");
        std::fs::write(&branch, r#"{"uuid":"u-2"}"#).unwrap();
        assert_eq!(recorded("u-2"), Some(true));
        let later = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(
            since("u-2", later),
            Some(false),
            "a branch from before the prompt is none of it"
        );
        std::fs::write(&branch, "{").unwrap();
        assert_eq!(recorded("u-2"), None, "a damaged branch may have named it");
        assert_eq!(since("u-2", later), Some(false));
    }
}

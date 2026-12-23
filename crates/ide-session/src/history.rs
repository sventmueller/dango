//! The past sessions of a folder that can be continued: those the thread index keeps, those Claude Code saved from a
//! terminal (experimental), and the Codex threads the running Codex last named; and a session's conversation read
//! back from Claude's transcript, also from a remote workspace's machine (phase 15 G4).

use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ide_thread::{Thread, ThreadIndex};

use crate::agents::CODEX_PRESET;
use crate::handle::{Handle, Inner};

mod recorded;

pub use ide_claude::history::PastSession;

/// A past session to continue.
#[derive(Debug, Clone)]
pub struct Resume {
    /// The CLI's id for it.
    pub session: String,
    /// The app's id for its thread, when the index knows it.
    pub thread: Option<ide_thread::ThreadId>,
    /// The title it had.
    pub title: Option<String>,
    /// The transcript the CLI saved, whose conversation is shown before it continues.
    pub transcript: Option<PathBuf>,
    /// The register's id of the agent of a session the app keeps no thread of, such as a Codex thread from outside
    /// the app; Claude's when none.
    pub agent: Option<String>,
}

/// The sessions of `cwd` that can be resumed, newest first: the index's, then — experimental — those the CLI saved
/// from a terminal, with the login shell's `env` naming its folder. Reads the disk.
pub fn past_sessions(env: &[(String, String)], cwd: &Path, limit: usize) -> Vec<(Resume, SystemTime)> {
    let config = config_dir(env);
    let index = ThreadIndex::open(&ThreadIndex::default_dir());
    let mut past: Vec<(Resume, SystemTime)> = entries_of(&index, cwd)
        .into_iter()
        .filter_map(|e| {
            let session = e.session.as_deref()?;
            Some((
                indexed(e, session, transcript_in(&config, cwd, session)),
                e.last_activity,
            ))
        })
        .collect();
    let known: BTreeSet<String> = past.iter().map(|(r, _)| r.session.clone()).collect();
    for session in ide_claude::history::list(&config, cwd) {
        if known.contains(&session.id) {
            continue;
        }
        let modified = session.modified;
        past.push((from_terminal(session), modified));
    }
    let known: BTreeSet<String> = past.iter().map(|(r, _)| r.session.clone()).collect();
    past.extend(
        past_threads(cwd)
            .into_iter()
            .filter(|(r, _)| !known.contains(&r.session)),
    );
    let mut past = newest_per_session(past);
    past.truncate(limit);
    past
}

/// `past` newest first, each session once: a rewound tab and the conversation it kept share one until the tab's
/// branch sends its first prompt.
fn newest_per_session(mut past: Vec<(Resume, SystemTime)>) -> Vec<(Resume, SystemTime)> {
    past.sort_by_key(|(_, when)| std::cmp::Reverse(*when));
    let mut seen = BTreeSet::new();
    past.retain(|(resume, _)| seen.insert(resume.session.clone()));
    past
}

/// Where Claude Code saved the transcript of its session `session` of `cwd`, with the login shell's `env` naming its
/// folder, when it did. Reads the disk.
pub fn transcript(env: &[(String, String)], cwd: &Path, session: &str) -> Option<PathBuf> {
    transcript_in(&config_dir(env), cwd, session)
}

/// Whether Claude Code's record of its session `session` in the folder of `driver` names the message `id`, also in a
/// branch of the conversation that changed since `since`; `None` where it saved no record, or one that cannot be read or
/// is damaged. Reads the disk.
pub fn recorded(driver: &crate::Driver, session: &str, id: &str, since: SystemTime) -> Option<bool> {
    recorded::find(&config_dir(driver.env()), driver.folder(), session, id, since)
}

/// The sessions Claude Code saved for `cwd` from a terminal, as its own session list shows them, with the login
/// shell's `env` naming its folder; experimental. Reads the disk.
pub fn cli_sessions(env: &[(String, String)], cwd: &Path) -> Vec<PastSession> {
    ide_claude::history::list(&config_dir(env), cwd)
}

/// The session `session` of `cwd` as `past_sessions` lists it, read without listing the others.
pub fn find_past_session(index: &ThreadIndex, env: &[(String, String)], cwd: &Path, session: &str) -> Option<Resume> {
    find_past_in(index, &config_dir(env), cwd, session, || past_threads(cwd))
}

/// `find_past_session` with the CLI's configuration folder `config` and the folder's Codex threads from `codex`.
fn find_past_in(
    index: &ThreadIndex,
    config: &Path,
    cwd: &Path,
    session: &str,
    codex: impl FnOnce() -> Vec<(Resume, SystemTime)>,
) -> Option<Resume> {
    let entry = entries_of(index, cwd)
        .into_iter()
        .find(|e| e.session.as_deref() == Some(session));
    if let Some(entry) = entry {
        return Some(indexed(entry, session, transcript_in(config, cwd, session)));
    }
    if let Some(past) = ide_claude::history::find(config, cwd, session) {
        return Some(from_terminal(past));
    }
    codex()
        .into_iter()
        .filter(|(resume, _)| resume.session == session)
        .min_by_key(|(_, when)| std::cmp::Reverse(*when))
        .map(|(resume, _)| resume)
}

/// The index's entries of `cwd`, newest first, as `without_mislabelled` leaves them.
fn entries_of<'a>(index: &'a ThreadIndex, cwd: &Path) -> Vec<&'a ide_thread::IndexEntry> {
    without_mislabelled(
        (index.list(&ide_thread::Filter::default()).into_iter())
            .filter(|e| e.cwd.as_deref() == Some(cwd))
            .collect(),
    )
}

/// `entries` without the copies that rewinding a Codex or OpenCode conversation once listed as Claude's under that
/// agent's session, which resume nothing.
pub fn without_mislabelled(entries: Vec<&ide_thread::IndexEntry>) -> Vec<&ide_thread::IndexEntry> {
    let claude = |e: &ide_thread::IndexEntry| e.agent == crate::agents::CLAUDE;
    let foreign: BTreeSet<&str> = (entries.iter().filter(|e| !claude(e)))
        .filter_map(|e| e.session.as_deref())
        .collect();
    (entries.iter().copied())
        .filter(|e| !claude(e) || !e.session.as_deref().is_some_and(|s| foreign.contains(s)))
        .collect()
}

fn indexed(entry: &ide_thread::IndexEntry, session: &str, transcript: Option<PathBuf>) -> Resume {
    Resume {
        transcript,
        session: session.to_string(),
        thread: Some(entry.id.clone()),
        title: Some(entry.title.clone()).filter(|t| !t.is_empty()),
        agent: None,
    }
}

fn from_terminal(session: ide_claude::history::PastSession) -> Resume {
    Resume {
        title: session.heading(),
        session: session.id,
        thread: None,
        transcript: Some(session.path),
        agent: None,
    }
}

/// Claude Code's configuration folder, as the login shell's `env` names it.
pub fn config_dir(env: &[(String, String)]) -> PathBuf {
    ide_claude::history::config_dir(env)
}

fn transcript_in(config: &Path, cwd: &Path, session: &str) -> Option<PathBuf> {
    if session.contains('/') {
        return None;
    }
    let path = config
        .join("projects")
        .join(ide_claude::history::project_folder(cwd))
        .join(format!("{session}.jsonl"));
    path.is_file().then_some(path)
}

/// `thread` with the conversation of the Claude transcript at `path`.
pub fn rebuild(thread: Thread, path: &Path) -> std::io::Result<Thread> {
    ide_claude::history::rebuild(thread, path)
}

const RETRY: Duration = Duration::from_secs(1);

/// `thread` with the conversation of Claude's session `session` in the remote workspace folder `cwd` (phase 15 G4), waiting up
/// to `patience` for the workspace's connection; `None` where the machine has no transcript or the connection stayed
/// closed. The transcript is copied into a private file of this Mac while the timeline is rebuilt from it, then
/// removed.
pub fn rebuild_remote(thread: Thread, cwd: &Path, session: &str, patience: Duration) -> Option<Thread> {
    let started = Instant::now();
    let transcript = loop {
        match ide_remote::claude_transcript(cwd, session) {
            Ok(found) => break found?,
            Err(_) if started.elapsed() < patience => std::thread::sleep(RETRY),
            Err(error) => {
                ide_core::diag::report("reading a remote session's transcript", error);
                return None;
            }
        }
    };
    let folder = ide_core::cache_dir().join("remote-transcripts");
    let file = folder.join(format!("{session}.jsonl"));
    let written = std::fs::create_dir_all(&folder).and_then(|()| {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&file)?
            .write_all(&transcript)
    });
    let rebuilt = written.and_then(|()| rebuild(thread, &file));
    let _ = std::fs::remove_file(&file);
    rebuilt.ok()
}

/// The file that keeps the Codex threads of each folder as `thread/list` last named them, for the session list.
fn history_file() -> PathBuf {
    ide_core::data_dir().join("codex-threads.json")
}

/// Asks the running Codex of `handle`, in this process or the server's, for the stored threads of `cwd`, also those
/// begun outside the app, and keeps them for the session list, which lists them as sessions to continue; nothing on
/// the other paths.
pub fn remember_threads(handle: &Handle, cwd: &Path) {
    let folder = cwd.to_string_lossy().into_owned();
    let keep = move |threads: Option<Vec<serde_json::Value>>| {
        let Some(threads) = threads else { return };
        if let Err(error) = keep_threads(&history_file(), folder, threads) {
            ide_core::diag::report("keeping the Codex threads", error);
        }
    };
    match handle.inner() {
        Inner::Remote(remote) => {
            if remote.kind.traits().lists_threads {
                let read = |reply| match reply {
                    Some(crate::handle::HandleReply::Threads(threads)) => threads,
                    _ => None,
                };
                remote.then(crate::handle::HandleCall::CodexThreads(cwd.to_path_buf()), read, keep);
            }
        }
        Inner::Claude(_) | Inner::Codex(_) | Inner::OpenCode(_) | Inner::Acp(_) => listed_threads(handle, cwd, keep),
    }
}

/// The stored threads of `cwd` that the running Codex of `handle` names, for `done`; `None` when it could not list
/// them, and no call at all on the other paths.
pub(crate) fn listed_threads(
    handle: &Handle,
    cwd: &Path,
    done: impl FnOnce(Option<Vec<serde_json::Value>>) + Send + 'static,
) {
    let session = match handle.inner() {
        Inner::Codex(session) => session,
        Inner::Claude(_) | Inner::OpenCode(_) | Inner::Acp(_) | Inner::Remote(_) => return,
    };
    let query = ide_codex::ThreadQuery {
        cwd: Some(cwd.to_path_buf()),
        limit: Some(50),
        ..ide_codex::ThreadQuery::default()
    };
    session.threads(&query).then(move |page| {
        let Ok(page) = page else { return done(None) };
        let threads: Vec<serde_json::Value> = page
            .threads
            .iter()
            .map(|t| {
                let title = t
                    .name
                    .clone()
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| t.preview.clone());
                serde_json::json!({"id": t.id, "title": title, "updated": t.updated_at})
            })
            .collect();
        done(Some(threads));
    });
}

/// Puts `threads` as those of `folder` into `file`, leaving the other folders' as they are.
fn keep_threads(file: &Path, folder: String, threads: Vec<serde_json::Value>) -> std::io::Result<()> {
    change_threads(file, |all| {
        all.insert(folder, serde_json::Value::from(threads));
        true
    })
}

/// Takes the Codex thread `id` out of the threads kept for `cwd`, once it was archived or deleted (E203); this reads
/// and writes a file, so it runs off the main thread.
pub fn forget_thread(cwd: &Path, id: &str) {
    let folder = cwd.to_string_lossy().into_owned();
    if let Err(error) = change_threads(&history_file(), |all| without_thread(all, &folder, id)) {
        ide_core::diag::report("forgetting a Codex thread", error);
    }
}

/// Drops the thread `id` from the threads of `folder` in `all`; whether it was there.
fn without_thread(all: &mut serde_json::Map<String, serde_json::Value>, folder: &str, id: &str) -> bool {
    let Some(threads) = all.get_mut(folder).and_then(serde_json::Value::as_array_mut) else {
        return false;
    };
    let before = threads.len();
    threads.retain(|thread| thread["id"].as_str() != Some(id));
    threads.len() != before
}

/// Changes the threads kept in `file` by `change`, which says whether it changed them, and writes them back then;
/// under a lock beside the file, as the replies of several sessions come in on threads of their own.
fn change_threads(
    file: &Path,
    change: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> bool,
) -> std::io::Result<()> {
    let mut lock_name = file.file_name().unwrap_or_default().to_os_string();
    lock_name.push(".lock");
    let lock_path = file.with_file_name(lock_name);
    if let Some(dir) = lock_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)?;
    lock.lock()?;
    let mut all: serde_json::Map<String, serde_json::Value> =
        ide_core::atomic_write::read_json(file)?.unwrap_or_default();
    if !change(&mut all) {
        return Ok(());
    }
    let bytes = serde_json::to_vec(&all).unwrap_or_default();
    ide_core::atomic_write::write(file, &bytes)
}

/// The Codex threads of `cwd` the running Codex last named, as sessions to continue. Reads the disk.
pub fn codex_threads(cwd: &Path) -> Vec<(Resume, SystemTime)> {
    past_threads(cwd)
}

/// The Codex threads of `cwd` the running Codex last named, newest first, as sessions to continue.
fn past_threads(cwd: &Path) -> Vec<(Resume, SystemTime)> {
    let all: serde_json::Value = std::fs::read(history_file())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    all[cwd.to_string_lossy().as_ref()]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let updated = u64::try_from(t["updated"].as_i64()?).ok()?;
            Some((
                Resume {
                    session: t["id"].as_str()?.to_string(),
                    thread: None,
                    title: t["title"].as_str().map(str::to_string).filter(|s| !s.is_empty()),
                    transcript: None,
                    agent: Some(CODEX_PRESET.to_string()),
                },
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(updated),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forgotten_thread_leaves_its_folder_and_no_other() {
        let mut all = serde_json::json!({
            "/p": [{"id": "a", "title": "A", "updated": 1}, {"id": "b", "title": "B", "updated": 2}],
            "/q": [{"id": "a", "title": "A", "updated": 1}],
        })
        .as_object()
        .cloned()
        .expect("an object");
        assert!(without_thread(&mut all, "/p", "a"));
        assert_eq!(all["/p"], serde_json::json!([{"id": "b", "title": "B", "updated": 2}]));
        assert_eq!(all["/q"].as_array().map(Vec::len), Some(1));
        assert!(!without_thread(&mut all, "/p", "a"), "already gone");
        assert!(!without_thread(&mut all, "/r", "b"), "no such folder");
    }

    fn read_all(file: &Path) -> serde_json::Map<String, serde_json::Value> {
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    #[test]
    fn replies_for_several_folders_at_once_lose_none_of_them() {
        let dir = ide_core::testing::scratch("codex-threads");
        let file = dir.join("codex-threads.json");
        let writers: Vec<_> = (0..8)
            .map(|n| {
                let file = file.clone();
                std::thread::spawn(move || {
                    for round in 0..10 {
                        let threads = vec![serde_json::json!({"id": round})];
                        keep_threads(&file, format!("/work/{n}"), threads).unwrap();
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let all = read_all(&file);
        assert_eq!(all.len(), 8, "{all:?}");
        assert!(all.values().all(|threads| threads[0]["id"] == 9), "{all:?}");
    }

    #[test]
    fn a_threads_file_that_does_not_parse_is_kept() {
        let dir = ide_core::testing::scratch("codex-threads-damaged");
        let file = dir.join("codex-threads.json");
        std::fs::write(&file, b"[\"newer\"]").unwrap();
        assert!(keep_threads(&file, "/work".into(), Vec::new()).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"[\"newer\"]");
        assert_eq!(
            std::fs::read(ide_core::atomic_write::bad_copy(&file)).unwrap(),
            b"[\"newer\"]"
        );
    }

    #[test]
    fn one_past_session_is_found_where_the_listing_would_take_it_from() {
        let dir = ide_core::testing::scratch("find-past");
        let cwd = Path::new("/work/find-past");
        let config = dir.path().join("config");
        let folder = config.join("projects").join(ide_claude::history::project_folder(cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let prompt = r#"{"type":"user","uuid":"u","message":{"role":"user","content":[{"type":"text","text":"From a terminal"}]}}"#;
        for session in ["indexed", "terminal"] {
            std::fs::write(folder.join(format!("{session}.jsonl")), prompt).unwrap();
        }
        let mut index = ThreadIndex::open(&dir.path().join("threads"));
        let entry = |id: &str, session: &str, archived: bool| ide_thread::IndexEntry {
            id: ide_thread::ThreadId::from(id),
            title: "Kept".into(),
            agent: "claude".into(),
            group: None,
            archived,
            last_activity: SystemTime::UNIX_EPOCH,
            status: ide_thread::Status::default(),
            session: Some(session.into()),
            cwd: Some(cwd.to_path_buf()),
            cost_usd: None,
        };
        index.upsert(entry("t1", "indexed", false)).unwrap();
        index.upsert(entry("t2", "archived", true)).unwrap();
        let kept = ide_thread::IndexEntry {
            title: "Kept · before the rewind".into(),
            last_activity: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1),
            ..entry("t3", "indexed", false)
        };
        index.upsert(kept).unwrap();
        let opencode = ide_thread::IndexEntry {
            title: "OpenCode".into(),
            agent: "opencode".into(),
            ..entry("t4", "ses_open", false)
        };
        index.upsert(opencode).unwrap();
        let mislabelled = ide_thread::IndexEntry {
            title: "OpenCode · before the rewind".into(),
            last_activity: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(2),
            ..entry("t5", "ses_open", false)
        };
        index.upsert(mislabelled).unwrap();
        let codex = || {
            let thread = Resume {
                session: "codex".into(),
                thread: None,
                title: Some("Codex".into()),
                transcript: None,
                agent: Some("codex".into()),
            };
            vec![(thread, SystemTime::UNIX_EPOCH)]
        };
        let find = |session: &str| find_past_in(&index, &config, cwd, session, codex);

        let indexed = find("indexed").unwrap();
        assert_eq!(
            indexed.thread,
            Some(ide_thread::ThreadId::from("t3")),
            "the newest entry of the session"
        );
        assert_eq!(indexed.title.as_deref(), Some("Kept · before the rewind"));
        assert_eq!(indexed.transcript, Some(folder.join("indexed.jsonl")));
        let terminal = find("terminal").unwrap();
        assert_eq!(
            (terminal.thread, terminal.title),
            (None, Some("From a terminal".into()))
        );
        assert_eq!(terminal.transcript, Some(folder.join("terminal.jsonl")));
        assert_eq!(find("codex").unwrap().agent.as_deref(), Some("codex"));
        assert_eq!(
            find("ses_open").unwrap().thread,
            Some(ide_thread::ThreadId::from("t4")),
            "a copy listed as Claude's under OpenCode's session is passed over"
        );
        assert!(find("archived").is_none(), "the listing leaves archived threads out");
        assert!(find("missing").is_none());
    }

    #[test]
    fn a_session_two_entries_share_is_listed_once_with_the_newer() {
        let resume = |session: &str, title: &str| Resume {
            session: session.into(),
            thread: None,
            title: Some(title.into()),
            transcript: None,
            agent: None,
        };
        let at = |secs| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        let past = vec![
            (resume("s1", "Tab"), at(1)),
            (resume("s2", "Other"), at(3)),
            (resume("s1", "Tab · before the rewind"), at(2)),
        ];
        let titles: Vec<_> = newest_per_session(past)
            .into_iter()
            .map(|(r, _)| r.title.unwrap_or_default())
            .collect();
        assert_eq!(titles, ["Other", "Tab · before the rewind"]);
    }
}

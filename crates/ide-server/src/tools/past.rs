//! The earlier threads of a project that are no longer open. Claude Code's transcripts can be searched and read; of
//! other agents the server knows the titles alone.

use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ide_mcp::link::Reason;
use ide_mcp::reading::{foreign, transcript};
use ide_session::agents::CLAUDE;
use ide_session::history::{self, Resume};
use ide_thread::{EntryKind, Lane, Thread, ThreadId, ThreadIndex};
use serde_json::{Value, json};

use super::calls::{Call, Project, Who, running};
use super::reading::{moment, pretty};
use crate::hub::Hub;

/// How many earlier threads are looked at.
const LOOKED_AT: usize = 500;
/// How long a search reads transcripts, whose files can be large.
const SEARCHING: Duration = Duration::from_secs(20);
/// The characters of a passage around what was found.
const PASSAGE: usize = 200;

/// The folders whose threads are the project's: its own, and the one the agent works in where that is another.
fn folders(who: &Who, project: &Project) -> Vec<PathBuf> {
    let own = (who.home.id == project.id && who.cwd != project.folder).then(|| who.cwd.clone());
    std::iter::once(project.folder.clone()).chain(own).collect()
}

/// The conversations that are open, which `workspaces` lists.
fn open(hub: &Hub) -> Result<HashSet<String>, Reason> {
    let running = running(hub)?;
    let sessions = running.iter().filter_map(|agent| agent.thread.session());
    let kept = hub.tabs().kept();
    let tabs = (kept.workspaces.iter())
        .flat_map(|workspace| &workspace.tabs)
        .filter_map(|tab| tab.conversation());
    Ok(sessions.chain(tabs).map(str::to_owned).collect())
}

pub(super) fn list(hub: &Hub, call: &Call, who: &Who, project: &Project) -> Result<String, Reason> {
    let env = hub.agents().login_environment();
    let open = open(hub)?;
    let mut past: Vec<(PathBuf, Resume, SystemTime)> = Vec::new();
    for folder in folders(who, project) {
        let found = history::past_sessions(&env, &folder, LOOKED_AT).into_iter();
        past.extend(
            found
                .filter(|(resume, _)| !open.contains(&resume.session))
                .map(|(resume, when)| (folder.clone(), resume, when)),
        );
    }
    past.sort_by_key(|(_, _, when)| std::cmp::Reverse(*when));
    let limit = usize::try_from(call.number("limit").unwrap_or(20).clamp(1, 100)).unwrap_or(20);
    let query = call.text("query").trim().to_lowercase();
    let index = ThreadIndex::open(&ThreadIndex::default_dir());
    let agent = |resume: &Resume| {
        let kept = (resume.thread.as_ref()).and_then(|id| index.get(id));
        (kept.map(|entry| entry.agent.clone()))
            .or_else(|| resume.agent.clone())
            .unwrap_or_else(|| CLAUDE.to_owned())
    };
    let until = Instant::now() + SEARCHING;
    let (mut listed, mut unread) = (Vec::new(), 0);
    for (folder, resume, when) in &past {
        if listed.len() == limit {
            break;
        }
        if call.cancel.is_cancelled() {
            return Err(super::asking::CANCELLED.into());
        }
        let mut around_it = None;
        let entry = |passage: Option<String>| {
            json!({
                "id": resume.session, "title": resume.title, "agent": agent(resume), "last": moment(*when),
                "readable": resume.transcript.is_some(), "passage": passage,
            })
        };
        if !query.is_empty() {
            if Instant::now() >= until {
                unread += 1;
                continue;
            }
            let titled = (resume.title.as_ref()).is_some_and(|title| title.to_lowercase().contains(&query));
            match passage(folder, resume, &query) {
                Some(passage) => {
                    let earlier = resume
                        .thread
                        .as_ref()
                        .map_or(&*resume.session, |thread| thread.as_str());
                    super::connectors::pass(hub, earlier, &who.key);
                    around_it = Some(passage);
                }
                None if titled => {}
                None => continue,
            }
        }
        listed.push(entry(around_it));
    }
    if listed.is_empty() && unread == 0 {
        return Ok("There is no such earlier thread in this project.".to_owned());
    }
    let more = if unread > 0 {
        format!("\nThe search ended before it read {unread} older threads; search for something rarer.")
    } else {
        String::new()
    };
    Ok(foreign("the earlier threads", &pretty(&Value::Array(listed))) + &more)
}

/// Where the user or the agent wrote `query`, in lower case, in the conversation of `resume`.
fn passage(folder: &Path, resume: &Resume, query: &str) -> Option<String> {
    let path = resume.transcript.as_deref()?;
    // Building the thread takes far longer than looking through the file, which holds the text as JSON has it.
    let escaped = serde_json::to_string(query).ok()?;
    if !file_has(path, escaped.trim_matches('"')) {
        return None;
    }
    let thread = rebuilt(folder, &resume.session, path)?;
    (thread.entries(&Lane::Main).iter().rev()).find_map(|entry| match &entry.kind {
        EntryKind::UserMessage(message) => around(&message.text, query),
        EntryKind::AgentMessage(message) => around(&message.markdown, query),
        _ => None,
    })
}

fn file_has(path: &Path, text: &str) -> bool {
    let Some(file) = ide_core::diag::unless_missing("searching a transcript", path, std::fs::File::open(path)) else {
        return false;
    };
    (BufReader::new(file).split(b'\n').map_while(Result::ok))
        .any(|line| String::from_utf8_lossy(&line).to_lowercase().contains(text))
}

/// The part of `text` around the first `query`, compared in lower case.
fn around(text: &str, query: &str) -> Option<String> {
    let line = text.lines().find(|line| line.to_lowercase().contains(query))?;
    let before = line.to_lowercase().split(query).next()?.chars().count();
    let from = before.saturating_sub(PASSAGE / 2);
    Some(line.chars().skip(from).take(PASSAGE).collect())
}

fn rebuilt(folder: &Path, session: &str, path: &Path) -> Option<Thread> {
    let fresh = Thread::new(ThreadId::from(session), CLAUDE, folder);
    history::rebuild(fresh, path)
        .inspect_err(|error| ide_core::diag::report("reading an earlier thread", error))
        .ok()
}

/// The last `messages` of the earlier thread `call` names.
pub(super) fn read(
    hub: &Hub,
    call: &Call,
    (who, project): (&Who, &Project),
    messages: usize,
) -> Result<String, Reason> {
    let env = hub.agents().login_environment();
    let index = ThreadIndex::open(&ThreadIndex::default_dir());
    let session = call.text("thread");
    let found = (folders(who, project).into_iter())
        .find_map(|folder| Some((history::find_past_session(&index, &env, &folder, session)?, folder)));
    let (resume, folder) =
        found.ok_or("There is no thread with this id; list them with `workspaces` and `past_threads`.")?;
    let earlier = resume.thread.as_ref().map_or(session, |thread| thread.as_str());
    super::connectors::pass(hub, earlier, &who.key);
    let path = resume
        .transcript
        .ok_or("The agent of this earlier thread keeps no transcript that can be read here.")?;
    let thread = rebuilt(&folder, session, &path).ok_or("The transcript of this thread cannot be read.")?;
    Ok(format!(
        "State: no longer open\n{}",
        foreign("the thread", &transcript(&thread, messages))
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passage_shows_the_line_around_what_was_found() {
        let text = format!("First.\n{} Der Übergang fehlt. {}", "a".repeat(400), "b".repeat(400));
        let passage = around(&text, "übergang").expect("found");
        assert!(passage.contains("Der Übergang fehlt."), "{passage}");
        assert_eq!(passage.chars().count(), PASSAGE);
        assert_eq!(around(&text, "nothing"), None);
    }
}

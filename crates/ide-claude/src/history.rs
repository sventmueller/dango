//! Past sessions from the CLI's own transcripts in `~/.claude/projects`; experimental, because the format is the
//! CLI's internal one. A listing leaves out the files it cannot read and reports them.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_core::LockIgnoringPoison;
use ide_core::diag::{report, unless_missing};
use serde_json::Value;

use ide_thread::Thread;

use crate::mapping::Mapper;
use crate::protocol::{Message, System};
use crate::tools;

/// How many lines from the start of a transcript are searched for the first prompt.
const HEAD_LINES: usize = 400;
/// How many bytes from the end of a transcript are searched for titles, which the CLI appends.
const TAIL_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastSession {
    /// Its id, which resuming names.
    pub id: String,
    /// The title the user set or the CLI generated.
    pub title: Option<String>,
    pub first_prompt: Option<String>,
    pub last_prompt: Option<String>,
    /// The git branch it began on.
    pub git_branch: Option<String>,
    /// When the transcript last changed.
    pub modified: SystemTime,
    pub path: PathBuf,
}

impl PastSession {
    /// What a list calls it, on one line: the title, else the first prompt's first line that is not blank.
    pub fn heading(&self) -> Option<String> {
        [&self.title, &self.first_prompt]
            .into_iter()
            .flatten()
            .map(|text| ide_thread::title_from(text))
            .find(|line| !line.is_empty())
    }
}

/// The CLI's configuration folder: `CLAUDE_CONFIG_DIR` from `env`, else `~/.claude`.
pub fn config_dir(env: &[(String, String)]) -> PathBuf {
    env.iter()
        .find(|(name, value)| name == "CLAUDE_CONFIG_DIR" && !value.is_empty())
        .map_or_else(|| ide_core::home().join(".claude"), |(_, value)| PathBuf::from(value))
}

/// The folder name the CLI files the transcripts of `cwd` under: every character but letters and digits becomes `-`.
pub fn project_folder(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// A transcript's summary as it was read, with the length and time of change the file had then.
type Summaries = HashMap<PathBuf, (u64, SystemTime, Option<PastSession>)>;

/// The summaries read so far, by folder, so that a listing reads only the transcripts that changed since. A folder's
/// lock is held while its transcripts are read, so listings at the same time read each of them once.
static SUMMARIES: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<Summaries>>>>> = LazyLock::new(Mutex::default);

/// What a report of a failed listing names.
const LISTING: &str = "listing Claude Code's earlier sessions";
/// What a report of an unreadable transcript names.
const READING: &str = "reading one of Claude Code's transcripts";

/// The sessions saved for `cwd`, most recent first.
pub fn list(config_dir: &Path, cwd: &Path) -> Vec<PastSession> {
    let folder = config_dir.join("projects").join(project_folder(cwd));
    let summaries = Arc::clone(SUMMARIES.lock_ignoring_poison().entry(folder.clone()).or_default());
    let mut known = summaries.lock_ignoring_poison();
    let Some(entries) = unless_missing(LISTING, &folder, std::fs::read_dir(&folder)) else {
        return Vec::new();
    };
    let mut read = Summaries::new();
    for path in entries
        .filter_map(|entry| unless_missing(LISTING, &folder, entry))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
    {
        let found = std::fs::metadata(&path).and_then(|m| Ok((m.len(), m.modified()?)));
        let Some((length, modified)) = unless_missing(READING, &path, found) else {
            continue;
        };
        let summary = match known.remove(&path) {
            Some((was, at, summary)) if was == length && at == modified => Some(summary),
            _ => unless_missing(READING, &path, read_summary(&path)),
        };
        if let Some(summary) = summary {
            read.insert(path, (length, modified, summary));
        }
    }
    let mut sessions: Vec<PastSession> = read.values().filter_map(|(_, _, s)| s.clone()).collect();
    *known = read;
    sessions.sort_by_key(|s| std::cmp::Reverse(s.modified));
    sessions
}

/// The session `id` saved for `cwd` as `list` has it, read from its transcript alone.
pub fn find(config_dir: &Path, cwd: &Path, id: &str) -> Option<PastSession> {
    if id.is_empty() || id.contains('/') {
        return None;
    }
    let path = config_dir
        .join("projects")
        .join(project_folder(cwd))
        .join(format!("{id}.jsonl"));
    unless_missing(READING, &path, read_summary(&path)).flatten()
}

/// The next line of a transcript; text that is no UTF-8 is replaced instead of ending it.
fn next_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    if reader.read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    let text = String::from_utf8(line).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
    Ok(Some(text))
}

/// The summary of the transcript at `path`; `None` when it holds neither a prompt nor a title.
fn read_summary(path: &Path) -> io::Result<Option<PastSession>> {
    let mut file = File::open(path)?;
    let modified = file.metadata()?.modified()?;
    let mut session = PastSession {
        id: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        title: None,
        first_prompt: None,
        last_prompt: None,
        git_branch: None,
        modified,
        path: path.to_path_buf(),
    };
    let mut head = BufReader::new(&file);
    for _ in 0..HEAD_LINES {
        let Some(line) = next_line(&mut head)? else {
            break;
        };
        // Answers and tool results, which can run to megabytes, add nothing here and are not parsed.
        let wanted = (session.git_branch.is_none() && line.contains("\"gitBranch\""))
            || (session.first_prompt.is_none() && line.contains("\"user\""))
            || names_a_title(&line);
        if !wanted {
            continue;
        }
        // The CLI may still be writing the last line, and one that is no record names no title.
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if session.git_branch.is_none() {
            session.git_branch = text(&record, "gitBranch");
        }
        if session.first_prompt.is_none() && is_prompt(&record) {
            session.first_prompt = prompt_text(&record);
        }
        learn_titles(&record, &mut session);
    }
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL_BYTES)))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    for line in String::from_utf8_lossy(&tail)
        .lines()
        .filter(|line| names_a_title(line))
    {
        // The seek cuts the first line of the tail.
        if let Ok(record) = serde_json::from_str::<Value>(line) {
            learn_titles(&record, &mut session);
        }
    }
    Ok((session.first_prompt.is_some() || session.title.is_some()).then_some(session))
}

/// Whether a transcript line may be one of the records `learn_titles` reads, judged by its text alone.
fn names_a_title(line: &str) -> bool {
    ["\"custom-title\"", "\"ai-title\"", "\"summary\"", "\"last-prompt\""]
        .iter()
        .any(|kind| line.contains(kind))
}

fn text(record: &Value, field: &str) -> Option<String> {
    record
        .get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn learn_titles(record: &Value, session: &mut PastSession) {
    match record.get("type").and_then(Value::as_str) {
        Some("custom-title") => session.title = text(record, "customTitle").or(session.title.take()),
        Some("ai-title") if session.title.is_none() => session.title = text(record, "aiTitle"),
        Some("summary") if session.title.is_none() => session.title = text(record, "summary"),
        Some("last-prompt") => session.last_prompt = text(record, "lastPrompt").or(session.last_prompt.take()),
        _ => {}
    }
}

/// Whether `record` is a prompt the user typed in the main conversation.
fn is_prompt(record: &Value) -> bool {
    record.get("type").and_then(Value::as_str) == Some("user")
        && record.get("isSidechain").and_then(Value::as_bool) != Some(true)
        && record.get("isMeta").and_then(Value::as_bool) != Some(true)
        && prompt_text(record).is_some()
}

fn prompt_text(record: &Value) -> Option<String> {
    let content = record.pointer("/message/content")?;
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty() && !text.starts_with('<')).then(|| text.to_string())
}

/// Hands the main conversation of a transcript as frames to `each`, one at a time, for `Mapper::for_history`; how
/// many records it skipped because it cannot read them.
fn frames(path: &Path, mut each: impl FnMut(Option<SystemTime>, &Message)) -> io::Result<usize> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut unreadable = 0;
    while let Some(line) = next_line(&mut reader)? {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            unreadable += 1;
            continue;
        };
        if ["isSidechain", "isMeta"]
            .iter()
            .any(|aside| record.get(aside).and_then(Value::as_bool) == Some(true))
        {
            continue;
        }
        let at = record.get("timestamp").and_then(Value::as_str).and_then(utc_time);
        match frame(record) {
            None | Some(Message::Unknown(_)) => {}
            Some(Message::Malformed(_)) => unreadable += 1,
            Some(message) => each(at, &message),
        }
    }
    Ok(unreadable)
}

/// The time `text` names in the form the CLI writes into its transcripts, such as `2026-11-09T22:00:00.123Z`.
fn utc_time(text: &str) -> Option<SystemTime> {
    let (date, clock) = text.strip_suffix('Z')?.split_once('T')?;
    let mut date = date.splitn(3, '-').map(str::parse::<i64>);
    let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut clock = clock.splitn(3, ':').map(str::parse::<u64>);
    let (hour, minute, second) = (clock.next()?.ok()?, clock.next()?.ok()?, clock.next()?.ok()?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let millis = format!("{fraction:0<3}").get(..3)?.parse::<u64>().ok()?;
    // Days since 1970 in the Gregorian calendar, after Howard Hinnant's `days_from_civil`.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = u64::try_from(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468).ok()?;
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second;
    Some(UNIX_EPOCH + Duration::from_secs(seconds) + Duration::from_millis(millis))
}

/// The frame a transcript record stands for: a slash command as the user typed it, and its output as the CLI sent
/// it while the session ran.
fn frame(mut record: Value) -> Option<Message> {
    match record.get("type").and_then(Value::as_str)? {
        "user" => {
            match record.get_mut("toolUseResult") {
                Some(Value::Object(result)) => result.retain(|field, _| tools::RESULT_FIELDS.contains(&field.as_str())),
                Some(other) => *other = Value::Null,
                None => {}
            }
            let typed = record
                .pointer("/message/content")
                .and_then(Value::as_str)
                .and_then(command);
            if let (Some(typed), Some(message)) = (typed, record.get_mut("message")) {
                message["content"] = Value::String(typed);
            }
            Some(Message::from_value(record))
        }
        "assistant" => Some(Message::from_value(record)),
        // A task's end that arrived while a turn ran: the transcript keeps it as a queued command, not as a message.
        "attachment"
            if record.pointer("/attachment/commandMode").and_then(Value::as_str) == Some("task-notification") =>
        {
            let prompt = record.pointer("/attachment/prompt").and_then(Value::as_str)?;
            Some(Message::from_value(serde_json::json!({
                "type": "user",
                "isReplay": true,
                "origin": {"kind": "task-notification"},
                "message": {"role": "user", "content": prompt},
            })))
        }
        "system" if record.get("subtype").and_then(Value::as_str) == Some("local_command") => {
            let content = record.get("content").and_then(Value::as_str)?;
            let output = between(content, "<local-command-stdout>", "</local-command-stdout>")
                .or_else(|| between(content, "<local-command-stderr>", "</local-command-stderr>"))?
                .trim();
            (!output.is_empty()).then(|| Message::System(System::LocalCommandOutput(output.to_string())))
        }
        _ => None,
    }
}

/// `/name args` of a slash command, which the transcript keeps as `<command-name>` and `<command-args>` tags.
fn command(content: &str) -> Option<String> {
    let name = between(content, "<command-name>", "</command-name>")?;
    let args = between(content, "<command-args>", "</command-args>").unwrap_or_default();
    Some(format!("{name} {args}").trim().to_string())
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = start + text[start..].find(close)?;
    Some(&text[start..end])
}

/// `thread` with the main conversation of the transcript at `path`, to show before resuming the session; a record
/// without its time gets the one before it, the first the transcript's. Records that cannot be read are left out and
/// reported. What the transcript leaves running or waiting ended with its last record.
pub fn rebuild(mut thread: Thread, path: &Path) -> io::Result<Thread> {
    let mut at = std::fs::metadata(path)?.modified()?;
    let mut mapper = Mapper::for_history();
    let unreadable = frames(path, |written, message| {
        at = written.unwrap_or(at);
        thread.apply_all(mapper.map(message, at));
    })?;
    if unreadable > 0 {
        report(READING, format!("{}: {unreadable} records left out", path.display()));
    }
    let left = thread.unfinished(at);
    thread.apply_all(left);
    Ok(thread)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::scratch;

    #[test]
    fn the_project_folder_replaces_every_separator() {
        assert_eq!(
            project_folder(Path::new("/private/tmp/claude-501/-Users-someone/a.b_c")),
            "-private-tmp-claude-501--Users-someone-a-b-c"
        );
    }

    #[test]
    fn sessions_are_listed_with_prompt_title_and_branch() {
        let config = scratch("list");
        let cwd = Path::new("/work/demo");
        let folder = config.join("projects").join(project_folder(cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let transcript = [
            r#"{"type":"session-owner","sessionId":"s1"}"#,
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"<command-name>/x</command-name>"}}"#,
            r#"{"type":"user","uuid":"u1","gitBranch":"main","isSidechain":false,"message":{"role":"user","content":[{"type":"text","text":"Fix the parser"}]}}"#,
            r#"{"type":"assistant","uuid":"a1","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"Done."}]}}"#,
            "not json",
            r#"{"type":"ai-title","aiTitle":"Parser fix","sessionId":"s1"}"#,
            r#"{"type":"last-prompt","lastPrompt":"Thanks","sessionId":"s1"}"#,
        ];
        std::fs::write(folder.join("s1.jsonl"), transcript.join("\n")).unwrap();
        std::fs::write(folder.join("empty.jsonl"), "").unwrap();
        std::fs::write(folder.join("notes.txt"), "x").unwrap();
        let sessions = list(&config, cwd);
        assert_eq!(sessions.len(), 1);
        let s = &sessions[0];
        assert_eq!(s.id, "s1");
        assert_eq!(s.first_prompt.as_deref(), Some("Fix the parser"));
        assert_eq!(s.title.as_deref(), Some("Parser fix"));
        assert_eq!(s.last_prompt.as_deref(), Some("Thanks"));
        assert_eq!(s.git_branch.as_deref(), Some("main"));
        let mut shown = 0;
        let unreadable = frames(&s.path, |_, _| shown += 1).unwrap();
        assert_eq!((shown, unreadable), (2, 1), "the meta record is left out unsaid");
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", cwd), &s.path).unwrap();
        let texts: Vec<String> = thread
            .entries(&ide_thread::Lane::Main)
            .iter()
            .map(|e| match &e.kind {
                ide_thread::EntryKind::UserMessage(m) => m.text.clone(),
                ide_thread::EntryKind::AgentMessage(m) => m.markdown.to_string(),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(texts, ["Fix the parser", "Done."]);
        let frames: Vec<(Option<&str>, Option<&str>)> = thread
            .entries(&ide_thread::Lane::Main)
            .iter()
            .map(|e| (e.uuid.as_deref(), e.follows.as_deref()))
            .collect();
        assert_eq!(frames, [(Some("u1"), None), (Some("a1"), Some("u1"))]);
    }

    #[test]
    fn text_that_is_no_utf_8_does_not_end_the_conversation() {
        let folder = scratch("no-utf8");
        let path = folder.join("s6.jsonl");
        let mut transcript = br#"{"type":"user","uuid":"u1","message":{"role":"user","content":"caf"#.to_vec();
        transcript.push(0xe9);
        transcript.extend_from_slice(b"\"}}\n");
        transcript.extend_from_slice(br#"{"type":"user","uuid":"u2","message":{"role":"user","content":"next"}}"#);
        std::fs::write(&path, transcript).unwrap();
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).unwrap();
        assert_eq!(thread.entries(&ide_thread::Lane::Main).len(), 2);
    }

    #[test]
    fn a_transcript_that_cannot_be_read_is_an_error_and_no_empty_conversation() {
        let folder = scratch("unreadable");
        let path = folder.join("s7.jsonl");
        std::fs::create_dir(&path).unwrap();
        assert!(rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).is_err());
        assert!(read_summary(&path).is_err());
    }

    #[test]
    fn a_question_the_transcript_leaves_open_waits_for_nothing_once_rebuilt() {
        let folder = scratch("open-question");
        let path = folder.join("s5.jsonl");
        let transcript = [
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":[{"type":"text","text":"Ask me"}]}}"#,
            r#"{"type":"assistant","uuid":"a1","message":{"id":"m1","role":"assistant","content":[{"type":"tool_use","id":"q1","name":"AskUserQuestion","input":{"questions":[{"question":"Which?","options":[]}]}}]}}"#,
        ];
        std::fs::write(&path, transcript.join("\n")).unwrap();
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).unwrap();
        let entry = thread.entry_by_key("q1").expect("the question is shown");
        assert!(
            matches!(&entry.kind, ide_thread::EntryKind::Question(q) if q.state == ide_thread::RequestState::Withdrawn),
            "{:?}",
            entry.kind
        );
        assert!(thread.pending_requests().is_empty());
    }

    #[test]
    fn a_rebuilt_session_shows_each_message_at_the_time_it_was_written() {
        let folder = scratch("times");
        let path = folder.join("s4.jsonl");
        let transcript = [
            r#"{"type":"user","uuid":"u1","timestamp":"2026-12-07T00:21:33.250Z","message":{"role":"user","content":[{"type":"text","text":"Hi"}]}}"#,
            r#"{"type":"assistant","uuid":"a1","timestamp":"2026-12-07T00:22:00Z","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"Hello."}]}}"#,
        ];
        std::fs::write(&path, transcript.join("\n")).unwrap();
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).unwrap();
        let millis: Vec<u128> = thread
            .entries(&ide_thread::Lane::Main)
            .iter()
            .map(|e| e.at.duration_since(UNIX_EPOCH).unwrap().as_millis())
            .collect();
        assert_eq!(millis, [1_796_602_893_250, 1_796_602_920_000]);
        assert_eq!(
            utc_time("2026-12-07T00:21:33.5Z"),
            Some(UNIX_EPOCH + Duration::from_millis(1_796_602_893_500))
        );
        assert_eq!(utc_time("1970-01-01T00:00:00Z"), Some(UNIX_EPOCH));
        assert_eq!(utc_time("2026-13-07T00:21:33Z"), None);
        assert_eq!(utc_time("yesterday"), None);
    }

    #[test]
    fn a_background_agent_ends_where_its_end_came_during_a_turn_without_its_call() {
        let folder = scratch("async");
        let path = folder.join("s3.jsonl");
        let transcript = [
            r#"{"type":"assistant","uuid":"a1","message":{"id":"m1","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_bg","name":"Agent","input":{"description":"review code","subagent_type":"general-purpose","prompt":"Review","run_in_background":true}}]}}"#,
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_bg","content":"Async agent launched successfully."}]},"toolUseResult":{"isAsync":true,"status":"async_launched","agentId":"agent7"}}"#,
            r#"{"type":"attachment","uuid":"q1","attachment":{"type":"queued_command","commandMode":"task-notification","prompt":"<task-notification>\n<task-id>agent7</task-id>\n<status>completed</status>\n<summary>Agent finished</summary>\n<usage><subagent_tokens>10</subagent_tokens><tool_uses>2</tool_uses><duration_ms>3000</duration_ms></usage>\n</task-notification>"}}"#,
        ];
        std::fs::write(&path, transcript.join("\n")).unwrap();
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).unwrap();
        let agent = thread.subagent("toolu_bg").expect("the call starts a subagent");
        assert_eq!(agent.status, ide_thread::TaskStatus::Completed);
        assert_eq!(agent.task_id.as_deref(), Some("agent7"));
        assert_eq!((agent.tokens, agent.elapsed), (10, std::time::Duration::from_secs(3)));
        assert!(
            !thread
                .entries(&ide_thread::Lane::Main)
                .iter()
                .any(|e| matches!(e.kind, ide_thread::EntryKind::UserMessage(_))),
            "the notification is no message of the user"
        );
    }

    #[test]
    fn a_slash_command_comes_back_as_typed_with_its_output() {
        let folder = scratch("command");
        let path = folder.join("s2.jsonl");
        let transcript = [
            r#"{"type":"user","isMeta":true,"uuid":"c0","message":{"role":"user","content":"<local-command-caveat>The command below was run directly.</local-command-caveat>"}}"#,
            r#"{"type":"user","uuid":"c1","message":{"role":"user","content":"<command-name>/mcp</command-name>\n            <command-message>mcp</command-message>\n            <command-args></command-args>"}}"#,
            r#"{"type":"system","subtype":"local_command","isMeta":false,"level":"info","uuid":"c2","content":"<local-command-stdout>8 MCP server(s): 5 connected.</local-command-stdout>"}"#,
            r#"{"type":"user","uuid":"c3","message":{"role":"user","content":"<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args>opus</command-args>"}}"#,
            r#"{"type":"system","subtype":"local_command","uuid":"c4","content":"<local-command-stdout></local-command-stdout>"}"#,
        ];
        std::fs::write(&path, transcript.join("\n")).unwrap();
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).unwrap();
        let texts: Vec<String> = thread
            .entries(&ide_thread::Lane::Main)
            .iter()
            .map(|e| match &e.kind {
                ide_thread::EntryKind::UserMessage(m) => format!("user: {}", m.text),
                ide_thread::EntryKind::AgentMessage(m) => format!("output: {}", m.markdown),
                other => format!("{other:?}"),
            })
            .collect();
        assert_eq!(
            texts,
            [
                "user: /mcp",
                "output: 8 MCP server(s): 5 connected.",
                "user: /model opus"
            ]
        );
    }

    type Picture = (String, Vec<u8>);

    #[test]
    fn a_pasted_picture_comes_back_with_its_message() {
        let folder = scratch("picture");
        let path = folder.join("s3.jsonl");
        let transcript = [
            r#"{"type":"user","uuid":"p1","message":{"role":"user","content":[{"type":"text","text":"Look"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw=="}}]}}"#,
            r#"{"type":"user","uuid":"p2","message":{"role":"user","content":[{"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":"/9j/"}}]}}"#,
        ];
        std::fs::write(&path, transcript.join("\n")).unwrap();
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).unwrap();
        let pictures: Vec<(String, Vec<Picture>)> = thread
            .entries(&ide_thread::Lane::Main)
            .iter()
            .filter_map(|e| match &e.kind {
                ide_thread::EntryKind::UserMessage(m) => Some((
                    m.text.clone(),
                    m.attachments
                        .iter()
                        .filter_map(|a| match a {
                            ide_thread::Attachment::Image { media_type, data, .. } => {
                                Some((media_type.clone(), data.to_vec()))
                            }
                            _ => None,
                        })
                        .collect(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            pictures,
            [
                (
                    "Look".to_string(),
                    vec![("image/png".to_string(), vec![0x89, b'P', b'N', b'G'])]
                ),
                (String::new(), vec![("image/jpeg".to_string(), vec![0xff, 0xd8, 0xff])]),
            ]
        );
    }

    #[test]
    fn a_listing_follows_transcripts_that_change_appear_and_go() {
        let config = scratch("list-again");
        let cwd = Path::new("/work/again");
        let folder = config.join("projects").join(project_folder(cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let prompt = |text: &str| {
            format!(
                r#"{{"type":"user","uuid":"u","message":{{"role":"user","content":[{{"type":"text","text":"{text}"}}]}}}}"#
            )
        };
        std::fs::write(folder.join("a.jsonl"), prompt("First")).unwrap();
        let titles = |sessions: Vec<PastSession>| -> Vec<(String, Option<String>)> {
            let mut titles: Vec<_> = sessions.into_iter().map(|s| (s.id, s.title)).collect();
            titles.sort();
            titles
        };
        assert_eq!(titles(list(&config, cwd)), [("a".to_string(), None)]);
        let renamed = format!(
            "{}\n{}",
            prompt("First"),
            r#"{"type":"custom-title","customTitle":"Renamed"}"#
        );
        std::fs::write(folder.join("a.jsonl"), renamed).unwrap();
        std::fs::write(folder.join("b.jsonl"), prompt("Second")).unwrap();
        assert_eq!(
            titles(list(&config, cwd)),
            [("a".to_string(), Some("Renamed".to_string())), ("b".to_string(), None)]
        );
        std::fs::remove_file(folder.join("a.jsonl")).unwrap();
        assert_eq!(titles(list(&config, cwd)), [("b".to_string(), None)]);
    }

    #[test]
    fn a_listing_takes_what_one_at_the_same_time_read() {
        let config = scratch("list-together");
        let cwd = Path::new("/work/together");
        let folder = config.join("projects").join(project_folder(cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("a.jsonl");
        std::fs::write(&path, r#"{"type":"custom-title","customTitle":"On disk"}"#).unwrap();
        let mut session = list(&config, cwd).remove(0);
        let summaries = Arc::clone(SUMMARIES.lock_ignoring_poison().get(&folder).unwrap());
        let mut reading = summaries.lock_ignoring_poison();
        reading.clear();
        std::thread::scope(|scope| {
            let second = scope.spawn(|| list(&config, cwd));
            let meta = std::fs::metadata(&path).unwrap();
            session.title = Some("Read by the first".into());
            reading.insert(path.clone(), (meta.len(), meta.modified().unwrap(), Some(session)));
            drop(reading);
            let titles: Vec<_> = second.join().unwrap().into_iter().map(|s| s.title).collect();
            assert_eq!(titles, [Some("Read by the first".to_string())]);
        });
    }

    #[test]
    fn one_session_is_found_as_the_listing_has_it_without_reading_the_others() {
        let config = scratch("find");
        let cwd = Path::new("/work/find");
        let folder = config.join("projects").join(project_folder(cwd));
        std::fs::create_dir_all(&folder).unwrap();
        let prompt = r#"{"type":"user","uuid":"u","message":{"role":"user","content":[{"type":"text","text":"Hi"}]}}"#;
        std::fs::write(folder.join("a.jsonl"), prompt).unwrap();
        std::fs::write(folder.join("blank.jsonl"), "").unwrap();
        let listed = list(&config, cwd).into_iter().find(|s| s.id == "a");
        assert_eq!(find(&config, cwd, "a"), listed);
        assert!(find(&config, cwd, "a").is_some());
        assert_eq!(find(&config, cwd, "blank"), None, "the listing leaves it out too");
        assert_eq!(find(&config, cwd, "missing"), None);
        assert_eq!(find(&config, cwd, "../find/a"), None);
    }

    #[test]
    fn records_with_nothing_for_the_list_are_skipped_without_losing_one_that_has_something() {
        let folder = scratch("prefilter");
        let path = folder.join("s4.jsonl");
        let answer = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{}"}}]}}}}"#,
            "x".repeat(64 * 1024)
        );
        let transcript = [
            answer.as_str(),
            r#"{"type":"attachment","gitBranch":"dev"}"#,
            r#"{"type":"user","message":{"role":"user","content":"First prompt"}}"#,
            r#"{"type":"summary","summary":"A summary"}"#,
            r#"{"type":"last-prompt","lastPrompt":"Last"}"#,
        ];
        std::fs::write(&path, transcript.join("\n")).unwrap();
        let session = read_summary(&path).unwrap().expect("it has a prompt");
        assert_eq!(session.git_branch.as_deref(), Some("dev"));
        assert_eq!(session.first_prompt.as_deref(), Some("First prompt"));
        assert_eq!(session.title.as_deref(), Some("A summary"));
        assert_eq!(session.last_prompt.as_deref(), Some("Last"));
        assert!(names_a_title(r#"{"type":"custom-title"}"#));
        assert!(!names_a_title(&answer));
    }

    #[test]
    fn a_missing_folder_lists_nothing() {
        assert!(list(&scratch("missing"), Path::new("/nowhere")).is_empty());
    }

    #[test]
    fn the_config_folder_follows_the_environment() {
        let env = vec![("CLAUDE_CONFIG_DIR".to_string(), "/custom".to_string())];
        assert_eq!(config_dir(&env), PathBuf::from("/custom"));
        assert!(config_dir(&[]).ends_with(".claude"));
    }

    #[test]
    fn a_heading_is_one_line_from_the_title_or_the_first_prompt() {
        let session = |title: Option<&str>, prompt: Option<&str>| PastSession {
            id: "s".into(),
            title: title.map(Into::into),
            first_prompt: prompt.map(Into::into),
            last_prompt: None,
            git_branch: None,
            modified: SystemTime::UNIX_EPOCH,
            path: PathBuf::new(),
        };
        let two_lines = Some("\nWhy is the list off?\nMove the age right");
        assert_eq!(
            session(None, two_lines).heading().as_deref(),
            Some("Why is the list off?")
        );
        assert_eq!(
            session(Some("Parser fix"), two_lines).heading().as_deref(),
            Some("Parser fix")
        );
        assert_eq!(
            session(Some("  "), two_lines).heading().as_deref(),
            Some("Why is the list off?")
        );
        assert_eq!(session(None, None).heading(), None);
    }

    #[test]
    fn what_the_transcript_leaves_running_has_ended_once_rebuilt() {
        let folder = scratch("left-running");
        let path = folder.join("s8.jsonl");
        let transcript = [
            r#"{"type":"assistant","uuid":"a1","message":{"id":"m1","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_bg","name":"Agent","input":{"description":"review code","subagent_type":"general-purpose","prompt":"Review","run_in_background":true}}]}}"#,
            r#"{"type":"user","uuid":"u1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_bg","content":"Async agent launched successfully."}]},"toolUseResult":{"isAsync":true,"status":"async_launched","agentId":"agent7"}}"#,
            r#"{"type":"assistant","uuid":"a2","message":{"id":"m2","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_sh","name":"Bash","input":{"command":"sleep 60"}}]}}"#,
        ];
        std::fs::write(&path, transcript.join("\n")).unwrap();
        let thread = rebuild(Thread::new(ide_thread::ThreadId::from("t"), "claude", &folder), &path).unwrap();
        let agent = thread.subagent("toolu_bg").expect("the call starts a subagent");
        assert_eq!(agent.status, ide_thread::TaskStatus::Stopped);
        let call = thread.entry_by_key("toolu_sh").expect("the command is shown");
        assert!(
            matches!(&call.kind, ide_thread::EntryKind::ToolCall(c) if c.status == ide_thread::ToolStatus::Failed),
            "{:?}",
            call.kind
        );
        assert!(!thread.busy());
    }
}

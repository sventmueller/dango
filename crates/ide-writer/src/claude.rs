//! `claude -p` as the writer when no model is chosen (E88): no tools, none of the user's or a project's
//! customizations, in an empty folder of its own, so that the checked request is all it gets besides the fixed
//! instruction. It signs in through `claude` itself (E21).

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_agent::Cancel;
use ide_core::LockIgnoringPoison;
use ide_core::explain::Explain;
use ide_process::private_dir::PrivateDir;
use ide_process::{Kind, Supervisor};
use serde_json::Value;
use splat_i18n::{t, tf};

use crate::purpose::{Answer, Ended, Failure, Purpose};

/// How long a stopped `claude` gets before it is killed.
const STOP_GRACE: Duration = Duration::from_millis(500);
/// How often a running request looks at its cancel.
const CANCEL_POLL: Duration = Duration::from_millis(100);

/// What one line of `claude -p --output-format stream-json` says.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// A piece of the answer.
    Text(String),
    /// How the model's message ended; `claude` may go on with another one.
    Ended(Ended),
    /// The end, with the whole answer.
    Done(String),
    /// The end, with what went wrong.
    Failed(String),
}

/// The arguments: print mode, the purpose's model, no tools, no customizations, no session left behind, the answer as
/// it streams.
fn arguments(purpose: &Purpose) -> Vec<&'static str> {
    vec![
        "-p",
        "--model",
        purpose.claude_model,
        "--tools",
        "",
        "--safe-mode",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--system-prompt",
        purpose.system,
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
    ]
}

/// What `line` of the output says, if anything this module uses.
fn parse(line: &str) -> Option<Event> {
    // Other programs' lines, such as a runtime's warnings, may stand between the messages.
    if !line.starts_with('{') {
        return None;
    }
    let value: Value = serde_json::from_str(line)
        .inspect_err(|error| ide_core::diag::report("reading a message of claude's answer", error))
        .ok()?;
    match value["type"].as_str()? {
        "stream_event" => {
            let event = &value["event"];
            let delta = &event["delta"];
            match event["type"].as_str()? {
                "content_block_delta" if delta["type"] == "text_delta" => {
                    Some(Event::Text(delta["text"].as_str().unwrap_or("").to_string()))
                }
                "message_delta" => Some(Event::Ended(match delta["stop_reason"].as_str()? {
                    "max_tokens" | "model_context_window_exceeded" => Ended::Cut,
                    "refusal" => Ended::Refused,
                    _ => Ended::Done,
                })),
                _ => None,
            }
        }
        "result" => {
            let text = value["result"].as_str().unwrap_or("").to_string();
            let failed = value["is_error"].as_bool().unwrap_or(false) || value["subtype"] != "success";
            Some(if failed { Event::Failed(text) } else { Event::Done(text) })
        }
        _ => None,
    }
}

/// Runs `program` on `text` for `purpose` with `environment` and hands each piece of the answer to `on`.
pub(crate) fn run(
    program: &Path,
    environment: &[(String, String)],
    purpose: &Purpose,
    text: &str,
    cancel: &Cancel,
    on: &mut dyn FnMut(&str),
) -> Result<Answer, Failure> {
    // An empty folder, where `claude` finds no project of the user's.
    let folder = PrivateDir::new(&format!("ide-{}", purpose.label.replace(' ', "-")))
        .map_err(|e| Failure::Failed(e.explain()))?;
    let mut command = Command::new(program);
    command
        .args(arguments(purpose))
        .current_dir(folder.path())
        .env_clear()
        .envs(environment.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    run_command(command, purpose, text, cancel, on)
}

fn run_command(
    command: Command,
    purpose: &Purpose,
    text: &str,
    cancel: &Cancel,
    on: &mut dyn FnMut(&str),
) -> Result<Answer, Failure> {
    let supervisor = Supervisor::global();
    let spawned = supervisor
        .spawn(command, Kind::Agent, format!("claude -p ({})", purpose.label))
        .map_err(|e| Failure::Failed(tf("claude ließ sich nicht starten: {}", &[&e.explain()])))?;
    let id = spawned.id;
    let beside = |name: &str, work: Box<dyn FnOnce() + Send>| {
        ide_core::thread::detach(name, work).map_err(|unstarted| {
            supervisor.stop(id, STOP_GRACE);
            Failure::Failed(tf("Konnte keinen Thread starten: {}", &[&unstarted.error.explain()]))
        })
    };
    if let Some(mut stdin) = spawned.stdin {
        let input = text.as_bytes().to_vec();
        let write = move || {
            // A claude that ends before it read everything says why itself.
            if let Err(error) = stdin.write_all(&input)
                && error.kind() != ErrorKind::BrokenPipe
            {
                ide_core::diag::report("handing claude its text", error);
            }
        };
        beside("claude-writer-stdin", Box::new(write))?;
    }
    let said = Arc::new(Mutex::new(String::new()));
    if let Some(mut stderr) = spawned.stderr {
        let said = said.clone();
        let read = move || {
            let mut text = Vec::new();
            if let Err(error) = stderr.read_to_end(&mut text) {
                ide_core::diag::report("reading claude's messages", error);
            }
            *said.lock_ignoring_poison() = String::from_utf8_lossy(&text).into_owned();
        };
        beside("claude-writer-stderr", Box::new(read))?;
    }
    let finished = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));
    {
        let (cancel, finished, stopped) = (cancel.clone(), finished.clone(), stopped.clone());
        let watch = move || {
            while !finished.load(Ordering::SeqCst) {
                if cancel.is_cancelled() {
                    stopped.store(true, Ordering::SeqCst);
                    Supervisor::global().stop(id, STOP_GRACE);
                    return;
                }
                std::thread::sleep(CANCEL_POLL);
            }
        };
        beside("claude-writer-cancel", Box::new(watch))?;
    }
    let mut outcome: Option<Result<String, Failure>> = None;
    let mut received = String::new();
    let mut ended = Ended::Done;
    if let Some(stdout) = spawned.stdout {
        for line in BufReader::new(stdout).lines() {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    outcome.get_or_insert_with(|| Err(Failure::Failed(error.explain())));
                    break;
                }
            };
            match parse(&line) {
                Some(Event::Text(piece)) => {
                    received.push_str(&piece);
                    on(&piece);
                }
                Some(Event::Ended(how)) => ended = how,
                Some(Event::Done(text)) => outcome = Some(Ok(if text.is_empty() { received.clone() } else { text })),
                Some(Event::Failed(text)) => outcome = Some(Err(Failure::Failed(text))),
                None => {}
            }
        }
    }
    let _ = supervisor.wait(id, Duration::from_secs(10));
    finished.store(true, Ordering::SeqCst);
    if stopped.load(Ordering::SeqCst) {
        return Err(Failure::Cancelled);
    }
    let answered = outcome.unwrap_or_else(|| {
        let said = said.lock_ignoring_poison().trim().to_string();
        Err(Failure::Failed(if said.is_empty() {
            t("claude hat ohne Antwort aufgehört.").to_string()
        } else {
            said
        }))
    });
    answered.map(|text| Answer { text, ended })
}

#[cfg(test)]
mod tests {
    use ide_core::testing::{Scratch, scratch, script};

    use super::*;
    use crate::testing::PURPOSE;

    #[test]
    fn the_stream_gives_pieces_of_text_and_its_end() {
        let piece = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Fix "}}}"#;
        assert_eq!(parse(piece), Some(Event::Text("Fix ".into())));
        let start = r#"{"type":"stream_event","event":{"type":"message_start","message":{}}}"#;
        assert_eq!(parse(start), None);
        let cut = r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}}"#;
        assert_eq!(parse(cut), Some(Event::Ended(Ended::Cut)));
        let done = r#"{"type":"result","subtype":"success","is_error":false,"result":"Fix the parser"}"#;
        assert_eq!(parse(done), Some(Event::Done("Fix the parser".into())));
        let failed =
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#;
        assert_eq!(
            parse(failed),
            Some(Event::Failed("Not logged in · Please run /login".into()))
        );
        assert_eq!(parse(r#"{"type":"system","subtype":"init"}"#), None);
        assert_eq!(parse("not json"), None);
    }

    #[test]
    fn claude_gets_no_tools_and_none_of_the_user_s_customizations() {
        let args = arguments(&PURPOSE);
        let after = |flag: &str| args.iter().position(|a| *a == flag).map(|i| args[i + 1]);
        assert_eq!(after("--tools"), Some(""));
        assert_eq!(after("--model"), Some(PURPOSE.claude_model));
        assert_eq!(after("--system-prompt"), Some(PURPOSE.system));
        assert!(args.contains(&"--safe-mode") && args.contains(&"--no-session-persistence"));
    }

    const FAKE: &str = r#"#!/bin/sh
piece() { printf '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"%s"}}}\n' "$1"; }
case "$FAKE" in
answer)
    input=$(cat)
    printf '{"type":"system","subtype":"init"}\n'
    piece "Fix "
    piece "parser"
    printf '{"type":"result","subtype":"success","is_error":false,"result":"got %s in %s with %s arguments"}\n' "$input" "$(pwd)" "$#"
    ;;
pieces)
    piece "Fix "
    piece "parser"
    printf '{"type":"result","subtype":"success","is_error":false,"result":""}\n'
    ;;
cut)
    piece "Fix "
    printf '{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}}\n'
    printf '{"type":"result","subtype":"success","is_error":false,"result":"Fix "}\n'
    ;;
refused)
    printf '{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}\n'
    ;;
garbled)
    piece "Fix "
    printf '\377\n'
    ;;
stderr)
    echo "  boom  " >&2
    exit 1
    ;;
slow)
    piece "Fix "
    exec sleep 30
    ;;
esac
"#;

    /// A folder with a stand-in for `claude` that answers as `mode` says, and the environment it runs in.
    fn fake(mode: &str) -> (Scratch, Vec<(String, String)>) {
        let dir = scratch("fake-claude");
        script(&dir, "claude", FAKE);
        let environment = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("FAKE".to_string(), mode.to_string()),
        ];
        (dir, environment)
    }

    fn ask(mode: &str, cancel_on_first_piece: bool) -> (Result<Answer, Failure>, Vec<String>) {
        let (dir, environment) = fake(mode);
        let cancel = Cancel::new();
        let mut pieces = Vec::new();
        let result = run(
            &dir.join("claude"),
            &environment,
            &PURPOSE,
            "the diff",
            &cancel,
            &mut |piece| {
                pieces.push(piece.to_string());
                if cancel_on_first_piece {
                    cancel.cancel();
                }
            },
        );
        (result, pieces)
    }

    #[test]
    fn claude_reads_the_request_in_an_empty_folder_that_is_gone_afterwards() {
        let (result, pieces) = ask("answer", false);
        assert_eq!(pieces, ["Fix ", "parser"]);
        let answer = result.unwrap().text;
        let folder = answer
            .strip_prefix("got the diff in ")
            .and_then(|rest| rest.strip_suffix(&format!(" with {} arguments", arguments(&PURPOSE).len())))
            .unwrap_or_else(|| panic!("{answer}"));
        let folder = Path::new(folder);
        assert!(
            folder
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ide-test-text-"),
            "{answer}"
        );
        assert!(!folder.exists(), "{answer}");
    }

    #[test]
    fn an_end_without_text_gives_the_pieces_that_streamed() {
        let whole = |text: &str, ended| {
            Ok(Answer {
                text: text.to_string(),
                ended,
            })
        };
        assert_eq!(ask("pieces", false).0, whole("Fix parser", Ended::Done));
        assert_eq!(ask("cut", false).0, whole("Fix ", Ended::Cut));
    }

    #[test]
    fn a_failed_end_or_a_silent_exit_says_what_claude_said() {
        assert_eq!(ask("refused", false).0, Err(Failure::Failed("Not logged in".into())));
        assert_eq!(ask("stderr", false).0, Err(Failure::Failed("boom".into())));
        assert_eq!(
            ask("nothing", false).0,
            Err(Failure::Failed(t("claude hat ohne Antwort aufgehört.").into()))
        );
    }

    #[test]
    fn output_that_cannot_be_read_fails_with_the_reason() {
        let (result, pieces) = ask("garbled", false);
        assert_eq!(pieces, ["Fix "]);
        assert!(
            matches!(&result, Err(Failure::Failed(why)) if why.contains("UTF-8")),
            "{result:?}"
        );
    }

    #[test]
    fn a_cancel_stops_claude_while_it_answers() {
        let started = std::time::Instant::now();
        let (result, pieces) = ask("slow", true);
        assert_eq!(result, Err(Failure::Cancelled));
        assert_eq!(pieces, ["Fix "]);
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    }

    #[test]
    fn a_program_that_does_not_start_says_so() {
        let missing = std::env::temp_dir().join("ide-no-such-claude/claude");
        let result = run(&missing, &[], &PURPOSE, "", &Cancel::new(), &mut |_| {});
        let prefix = tf("claude ließ sich nicht starten: {}", &[""]);
        assert!(
            matches!(&result, Err(Failure::Failed(why)) if why.starts_with(&prefix) && why.len() > prefix.len()),
            "{result:?}"
        );
    }
}

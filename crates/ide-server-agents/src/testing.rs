//! A server of agent sessions alone with a Claude to run in it, for the tests of the crates above this one too.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_core::explain::Explained;
use ide_server_common::clients::Clients;
use ide_server_common::origin::{Asker, Origin};
use ide_server_tabs::Tabs;
use ide_session::{Command, PortableLaunch, Prompt, Reply as SessionReply};
use ide_thread::actor::Actor;
use ide_thread::{EntryKind, Lane, Notice, Thread};
use ide_wire::{Content, Reply};

use crate::agents::{Agents, Caller, Clock, Host};
use crate::sessions;

/// How long an answer may take.
pub const WAIT: Duration = Duration::from_secs(30);

/// Tabs, clients and agent sessions without the rest of a server.
pub struct Server {
    tabs: Tabs,
    connected: Clients,
    agents: Agents,
}

impl Server {
    pub fn new() -> Arc<Server> {
        Arc::new_cyclic(|me: &Weak<Server>| Server {
            tabs: Tabs::default(),
            connected: Clients::default(),
            agents: Agents::new(me.clone()),
        })
    }

    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    pub fn agents(&self) -> &Agents {
        &self.agents
    }

    pub fn connected(&self) -> &Clients {
        &self.connected
    }
}

impl Host for Server {
    fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    fn connected(&self) -> &Clients {
        &self.connected
    }

    fn agents(&self) -> &Agents {
        &self.agents
    }

    fn start_tab(&self, _: &str, _: &Actor) -> Result<Option<u64>, Explained> {
        Err(Explained("this server starts no tabs".into()))
    }

    fn prompt_goes(&self, _: &str, _: u64, _: &str, _: &Thread) {}

    fn prompt_waits(&self, _: &str, _: &Prompt) {}
}

/// The user at the server's own machine.
pub fn local() -> Actor {
    Origin::Local.actor()
}

/// A client at the server's own machine.
pub fn client() -> Asker {
    Origin::Local.asker()
}

/// Client `client` of this machine.
pub fn caller(client: u64) -> Caller {
    Caller {
        client,
        actor: local(),
        here: true,
        proven: true,
    }
}

/// The launch of a `claude` in `dir` that answers `initialize` and then reads on, saying of each prompt only that it
/// began, and not even that while a file `silent` lies beside it; with a file `dies` it ends at a prompt instead.
pub fn claude_stand_in(dir: &Path) -> PortableLaunch {
    let init = r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-1","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}"#;
    std::fs::write(dir.join("init.json"), format!("{init}\n")).expect("writes");
    let script = dir.join("claude");
    let body = r#"#!/bin/sh
here=$(dirname "$0")
read -r init
cat "$here/init.json"
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*)
    [ -e "$here/dies" ] && exit 0
    id=${line##*'"uuid":"'}
    [ -e "$here/silent" ] || printf '{"type":"command_lifecycle","command_uuid":"%s","state":"started"}\n' "${id%%'"'*}"
  esac
done
"#;
    std::fs::write(&script, body).expect("writes");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let mut launch = ide_session::Launch::new(
        ide_session::AgentPath::claude(script),
        dir,
        env,
        ide_session::UserChoices::default(),
    );
    launch.trusted = true;
    launch.portable().expect("crosses")
}

/// The launch of a `claude` in `dir` whose plan refuses every turn while its configuration folder is not called
/// `second`; it notes that folder and its command line in `starts`, and says "done" once a turn goes through.
pub fn limited_claude(dir: &Path) -> PortableLaunch {
    let body = r#"#!/bin/sh
here=$(dirname "$0")
account=$(basename "$CLAUDE_CONFIG_DIR")
printf '%s %s\n' "$account" "$*" >> "$here/starts"
while IFS= read -r frame; do
    case "$frame" in
        *'"type":"control_request"'*)
            id=$(printf '%s' "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
            printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "$id"
            ;;
        *'"type":"user"'*)
            printf '{"type":"system","subtype":"init","session_id":"CONVERSATION","cwd":"/","model":"claude-haiku-5-5","permissionMode":"default","tools":[]}\n'
            if [ "$account" = second ]; then
                printf '%s\n' '{"type":"assistant","message":{"id":"reply","content":[{"type":"text","text":"done"}]},"parent_tool_use_id":null}'
                printf '{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"CONVERSATION"}\n'
            else
                printf '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4102444800,"rateLimitType":"five_hour"}}\n'
                printf '{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["limit reached"],"session_id":"CONVERSATION"}\n'
            fi
            ;;
    esac
done
"#;
    let program = ide_core::testing::script(dir, "claude", &body.replace("CONVERSATION", CONVERSATION));
    let mut launch = ide_session::Launch::new(
        ide_session::AgentPath::claude(program),
        dir,
        login(&dir.join("first")),
        ide_session::UserChoices::default(),
    );
    launch.trusted = true;
    launch.portable().expect("crosses")
}

/// Starts the session of [`claude_stand_in`]; its number.
pub fn start_claude(agents: &Agents, dir: &Path) -> u64 {
    start_launch(agents, &claude_stand_in(dir))
}

/// Starts the session of `launch`; its number.
pub fn start_launch(agents: &Agents, launch: &PortableLaunch) -> u64 {
    let (tell, heard) = std::sync::mpsc::channel();
    agents.start_here(
        launch.clone(),
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    let started = heard.recv_timeout(WAIT).expect("an answer");
    started.expect("the stand-in starts")
}

/// Ends session `session`.
pub fn end(agents: &Agents, session: u64) {
    let (tell, ended) = std::sync::mpsc::channel();
    let answer = move |reply| {
        let _ = tell.send(reply);
    };
    agents.end(session, Box::new(answer));
    assert_eq!(ended.recv_timeout(WAIT), Ok(Ok(())));
}

/// Sends `command` to session `session` as client 1 under its id `once` and waits for the answer.
pub fn once(agents: &Agents, session: u64, command: &Command, once: &str) -> Reply {
    once_by(agents, 1, session, command, once)
}

/// [`once`] as client `client`.
pub fn once_by(agents: &Agents, client: u64, session: u64, command: &Command, once: &str) -> Reply {
    let (tell, heard) = std::sync::mpsc::channel();
    agents.command_once(
        (caller(client), session),
        &Content::of(command).expect("serializes"),
        (once, Clock::UNKNOWN),
        Box::new(move |reply| {
            let _ = tell.send(reply);
        }),
    );
    heard.recv_timeout(WAIT).expect("an answer")
}

/// Lets the agents' thread work until `done` holds.
#[track_caller]
pub fn until(agents: &Agents, session: u64, what: &str, done: impl Fn() -> bool) {
    ide_core::testing::eventually(WAIT, what, || {
        done() || {
            let _ = sessions::command(agents, session, Command::State);
            false
        }
    });
}

/// The thread of `session`.
pub fn thread(agents: &Agents, session: u64) -> Thread {
    match sessions::command(agents, session, Command::Thread) {
        Some(SessionReply::Thread(thread)) => *thread,
        other => panic!("no thread: {other:?}"),
    }
}

/// Whether the thread of `session` warns with words that hold `text`.
pub fn warns(agents: &Agents, session: u64, text: &str) -> bool {
    let thread = thread(agents, session);
    (thread.entries(&Lane::Main).iter())
        .any(|entry| matches!(&entry.kind, EntryKind::Notice(Notice::Info { text: told, .. }) if told.contains(text)))
}

/// Whether `reply` says that a prompt was taken for a turn.
pub fn sent(reply: &Reply) -> bool {
    let Reply::Answer(Some(json)) = reply else {
        return false;
    };
    matches!(json.read(), Ok(SessionReply::Sent(Ok(_))))
}

/// The conversation the launches of the tests about Claude's records begin.
pub const CONVERSATION: &str = "0b7d3a52-3c1e-4f8f-9c53-6a1f1d1f6a12";

/// The login environment whose Claude keeps its records in `config`.
pub fn login(config: &Path) -> Vec<(String, String)> {
    vec![
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("CLAUDE_CONFIG_DIR".into(), config.display().to_string()),
    ]
}

/// The record Claude keeps in `config` of [`CONVERSATION`] in `folder`, holding `text`.
pub fn record(config: &Path, folder: &Path, text: &str) {
    for folder in [folder.to_path_buf(), folder.canonicalize().expect("a folder")] {
        let project: String = (folder.to_string_lossy().chars())
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let project = config.join("projects").join(project);
        std::fs::create_dir_all(&project).expect("a folder for the record");
        std::fs::write(project.join(format!("{CONVERSATION}.jsonl")), text).expect("recorded");
    }
}

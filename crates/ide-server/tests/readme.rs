//! The example conversation in `crates/ide-wire/README.md` is what a real server says.
#![expect(clippy::unwrap_used, reason = "test support: a failure is the test's report")]

use std::collections::VecDeque;
use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use ide_process::framing;
use ide_server::Hub;
use ide_wire::Endpoint;
use serde_json::Value;

const README: &str = include_str!("../../ide-wire/README.md");

/// The folder the page names, which is one of the test's own here.
const FOLDER: &str = "/home/ada/garden";

/// The agent the page names, which is [`AGENT`] here.
const PROGRAM: &str = "/usr/local/bin/claude";

/// A `claude` that answers the first prompt with the words of the page and asks its question after the second; it goes on
/// with the first answer where the file `read-<n>` beside it says that the client read for the nth time.
const AGENT: &str = r#"#!/bin/sh
say() {
  printf '{"type":"stream_event","session_id":"s-1","event":%s}\n' "$1"
}
piece() {
  say '{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"'"$1"'"}}'
}
begin() {
  say '{"type":"message_start","message":{"id":"'"$1"'","type":"message","role":"assistant","content":[]}}'
  say '{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}'
}
waits() {
  until [ -e "${0%/*}/read-$1" ]; do sleep 0.02; done
}
end() {
  printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"","session_id":"s-1"}'
}
while IFS= read -r frame; do
  case "$frame" in
    *'"type":"control_request"'*)
      id=${frame##*'"request_id":"'}
      printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "${id%%'"'*}"
      ;;
    *'"type":"control_response"'*)
      end
      ;;
    *'"type":"user"'*)
      id=${frame##*'"uuid":"'}
      printf '{"type":"command_lifecycle","command_uuid":"%s","state":"started"}\n' "${id%%'"'*}"
      case "$frame" in
        *'Which beds'*)
          begin m-1
          piece 'The toma'
          waits 1
          piece 'toes.'
          waits 2
          end
          ;;
        *)
          printf '%s\n' '{"type":"control_request","request_id":"q-1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"open-valve 3"},"tool_use_id":"t-1"}}'
          ;;
      esac
      ;;
  esac
done
"#;

/// Fields whose values the page makes up and the server gives.
const GIVEN: [&str; 7] = [
    "instance",
    "version",
    "workspace",
    "session",
    "feed",
    "generation",
    "entry",
];

/// Where `told`, a message of the page, is not what the server said in `said`, which may hold more; notes the values
/// the server gave with those of the page they stand for.
fn differs(told: &Value, said: &Value, place: &str, given: &mut Vec<(String, String)>) -> Option<String> {
    match (told, said) {
        (Value::Object(fields), Value::Object(all)) => fields.iter().find_map(|(name, told)| {
            let place = format!("{place}.{name}");
            let Some(said) = all.get(name) else {
                return Some(format!("{place} is missing"));
            };
            if GIVEN.contains(&name.as_str()) && told.is_string() == said.is_string() {
                let named = |value: &Value| match value {
                    Value::String(_) => value.to_string(),
                    _ => format!("\"{name}\":{value}"),
                };
                given.push((named(told), named(said)));
                return None;
            }
            differs(told, said, &place, given)
        }),
        (Value::Array(told), Value::Array(said)) => {
            let mut rest = said.iter();
            (told.iter().enumerate()).find_map(|(at, told)| {
                let found = rest.any(|said| differs(told, said, "", &mut given.clone()).is_none());
                (!found).then(|| format!("{place} has no {told} as its entry {at}: {said:?}"))
            })
        }
        _ => (told != said).then(|| format!("{place} is {said}, not {told}")),
    }
}

struct Server {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    /// What came before the page expected it.
    early: VecDeque<Value>,
}

impl Server {
    fn send(&mut self, message: &str) {
        self.stream.write_all(&framing::frame(message.as_bytes())).unwrap();
    }

    /// The next message that answers the request, or is the notification, that `told` is.
    fn next_like(&mut self, told: &Value) -> Value {
        let is_it = |said: &Value| (said.get("id"), said.get("method")) == (told.get("id"), told.get("method"));
        if let Some(at) = self.early.iter().position(is_it) {
            return self.early.remove(at).unwrap();
        }
        loop {
            let body = framing::read(&mut self.reader).unwrap().unwrap();
            let said = serde_json::from_slice(&body).unwrap();
            if is_it(&said) {
                return said;
            }
            self.early.push_back(said);
        }
    }
}

#[test]
fn the_example_of_the_page_is_what_a_server_says() {
    let dir = ide_core::testing::Scratch::new("server-readme");
    let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
    ide_server::serve(endpoint.listen().unwrap(), Hub::new("9.9.9", |_| {})).unwrap();
    let folder = dir.path().canonicalize().unwrap().join("garden");
    std::fs::create_dir(&folder).unwrap();
    let agent = dir.path().join("claude");
    std::fs::write(&agent, AGENT).unwrap();
    std::fs::set_permissions(&agent, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut given = vec![
        (format!("\"{FOLDER}\""), format!("\"{}\"", folder.display())),
        (format!("\"{PROGRAM}\""), format!("\"{}\"", agent.display())),
    ];

    let stream = endpoint.connect().unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut server = Server {
        reader: BufReader::new(stream.try_clone().unwrap()),
        stream,
        early: VecDeque::new(),
    };
    let (mut answers, mut reads) = (0, 0);
    let mut read = None;
    for line in README.lines() {
        let as_given = |line: &str| {
            given
                .iter()
                .fold(line.to_owned(), |line, (told, said)| line.replace(told, said))
        };
        if let Some(sent) = line.strip_prefix("→ ") {
            let sent = as_given(sent);
            server.send(&sent);
            read = sent.contains(r#""method":"feed/read""#).then_some(sent);
        } else if let Some(told) = line.strip_prefix("← ") {
            let told = serde_json::from_str(&as_given(told)).unwrap();
            let mut said = server.next_like(&told);
            // The agent answers in its own time, so a client reads again with the next news.
            while let Some(read) = read
                .as_deref()
                .filter(|_| differs(&told, &said, "", &mut given.clone()).is_some())
            {
                server.next_like(&serde_json::json!({"method": "feed/fed"}));
                server.send(read);
                said = server.next_like(&told);
            }
            assert_eq!(differs(&told, &said, "", &mut given), None, "the page has {line}");
            answers += 1;
            if read.is_some() && told.get("id").is_some() {
                reads += 1;
                std::fs::write(dir.path().join(format!("read-{reads}")), "").unwrap();
                read = None;
            }
        }
    }
    assert!(answers > 12 && reads == 4, "the page has no example");
}

#[test]
fn the_frame_of_the_page_has_the_length_it_says() {
    let body = r#"{"jsonrpc":"2.0","id":2,"method":"connection/ping"}"#;
    assert!(README.contains(body) && README.contains(&format!("Content-Length: {}\\r\\n", body.len())));
}

#[test]
fn the_page_names_every_limit() {
    let limits = ide_wire::Limits {
        message_bytes: Some(1),
        piece_bytes: Some(1),
        silence_ms: Some(1),
        once_ms: Some(1),
        ..ide_wire::Limits::default()
    };
    let named = serde_json::to_value(limits).unwrap();
    for name in named.as_object().unwrap().keys() {
        assert!(README.contains(&format!("| `{name}` |")), "{name}");
    }
}

#[test]
fn the_page_names_every_subject_and_every_call() {
    let rows: Vec<Vec<&str>> = (README.lines())
        .filter(|line| line.starts_with("| `"))
        .map(|line| line.split('|').map(str::trim).collect::<Vec<_>>())
        .filter(|row| row.len() == 6)
        .collect();
    let methods = |column: usize| -> Vec<String> {
        let of_row = |row: &Vec<&str>| -> Vec<String> {
            let subject = row[1].trim_matches('`');
            let verbs = row[column].split(", ").filter(|verb| !verb.is_empty());
            verbs
                .map(|verb| format!("{subject}/{}", verb.trim_matches('`')))
                .collect()
        };
        let mut methods: Vec<_> = rows.iter().flat_map(of_row).collect();
        methods.sort();
        methods
    };
    // serde names the variants as it refuses another.
    fn known<T: serde::de::DeserializeOwned>() -> Vec<String> {
        let refused = serde_json::from_str::<T>(r#"{"method":"none"}"#)
            .err()
            .unwrap()
            .to_string();
        let mut names: Vec<_> = refused.split('`').skip(3).step_by(2).map(str::to_owned).collect();
        names.sort();
        names
    }
    let mut calls = known::<ide_wire::Call>();
    calls.extend(ide_wire::session::VERBS.iter().map(|verb| verb.method.to_owned()));
    calls.sort();
    calls.dedup();
    assert_eq!(methods(3), calls);
    assert_eq!(methods(4), known::<ide_wire::Event>());
}

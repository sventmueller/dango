//! The client against a stand-in for the web services on the loopback, so no test leaves the machine.

#![expect(clippy::expect_used, reason = "test helpers, which allow-expect-in-tests misses")]

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_cloud::{Priority, Value};
use ide_cloud_web::{Environment, Error, Pairing, TokenFile, WebCloud};
use serde_json::{Value as Json, json};

/// A request the stand-in received: its path with the query, and its body.
#[derive(Debug, Clone)]
struct Heard {
    target: String,
    body: Json,
}

/// What the stand-in answers next: a status, extra headers and a body.
type Canned = (u16, Vec<(String, String)>, Json);

struct Stand {
    base: String,
    heard: Arc<Mutex<Vec<Heard>>>,
    answers: Arc<Mutex<VecDeque<Canned>>>,
}

impl Stand {
    fn new() -> Stand {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
        let base = format!("http://{}", listener.local_addr().expect("has an address"));
        let heard: Arc<Mutex<Vec<Heard>>> = Arc::default();
        let answers: Arc<Mutex<VecDeque<Canned>>> = Arc::default();
        let (into, from) = (Arc::clone(&heard), Arc::clone(&answers));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().expect("clones"));
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut length = 0usize;
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
                let body = serde_json::from_slice(&body).unwrap_or(Json::Null);
                into.lock().expect("locks").push(Heard { target, body });
                let (status, headers, body) =
                    from.lock()
                        .expect("locks")
                        .pop_front()
                        .unwrap_or((200, Vec::new(), json!({ "records": [] })));
                let body = body.to_string();
                let mut answer = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n",
                    body.len()
                );
                for (name, value) in headers {
                    answer.push_str(&format!("{name}: {value}\r\n"));
                }
                answer.push_str("\r\n");
                answer.push_str(&body);
                let _ = (&stream).write_all(answer.as_bytes());
            }
        });
        Stand { base, heard, answers }
    }

    fn answer(&self, status: u16, headers: &[(&str, &str)], body: Json) {
        let headers = headers
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect();
        self.answers.lock().expect("locks").push_back((status, headers, body));
    }

    fn heard(&self) -> Vec<Heard> {
        self.heard.lock().expect("locks").clone()
    }
}

fn paired(name: &str, token: &str) -> TokenFile {
    let dir = std::env::temp_dir().join(format!("ide-cloud-web-mock-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let tokens = TokenFile::new(dir.join("web-token.json"));
    tokens.pair(Environment::Development, token).expect("pairs");
    tokens
}

fn cloud(stand: &Stand, tokens: &TokenFile) -> WebCloud {
    let transport = ide_net::Service::new("test", Duration::from_secs(5), Duration::from_secs(5));
    WebCloud::with_transport(Box::new(transport), &stand.base, "iCloud.test", tokens.clone())
}

fn token_of(target: &str) -> String {
    target.split("ckWebAuthToken=").nth(1).unwrap_or_default().to_owned()
}

#[test]
fn each_answer_s_token_goes_with_the_next_request_and_into_the_file() {
    let stand = Stand::new();
    let tokens = paired("rotate", "first+token=");
    let cloud = cloud(&stand, &tokens);
    stand.answer(
        200,
        &[("X-Apple-CloudKit-Web-Auth-Token", "second")],
        json!({ "records": [] }),
    );
    stand.answer(200, &[], json!({ "records": [], "ckWebAuthToken": "third" }));
    cloud
        .query(Priority::Control, "Command", &["command"])
        .expect("queries");
    cloud
        .lookup(Priority::Control, &["here-1".to_owned()], &[])
        .expect("looks up");
    cloud
        .delete_all(Priority::Control, &["cmd-1".to_owned()])
        .expect("deletes");
    let heard = stand.heard();
    let sent: Vec<String> = heard.iter().map(|heard| token_of(&heard.target)).collect();
    assert_eq!(sent, ["first%2Btoken%3D", "second", "third"]);
    assert!(
        heard[0]
            .target
            .starts_with("/database/1/iCloud.test/development/private/records/query?ckAPIToken=")
    );
    assert_eq!(heard[0].body["query"]["recordType"], "Command");
    assert_eq!(heard[0].body["desiredKeys"], json!(["command"]));
    let stored = std::fs::read_to_string(tokens.path()).expect("reads");
    assert!(stored.contains("\"third\""), "{stored}");
}

#[test]
fn a_refused_token_marks_the_pairing_stale_and_nothing_goes_out_until_a_mac_pairs_again() {
    let stand = Stand::new();
    let tokens = paired("auth", "expired");
    let cloud = cloud(&stand, &tokens);
    stand.answer(
        421,
        &[],
        json!({ "serverErrorCode": "AUTHENTICATION_REQUIRED", "reason": "request needs authorization" }),
    );
    let refused = cloud.query(Priority::Control, "Command", &[]);
    assert!(matches!(refused, Err(Error::Auth(_))), "{refused:?}");
    assert!(matches!(cloud.pairing(), Pairing::Stale(_)));
    assert_eq!(cloud.query(Priority::Control, "Command", &[]), Err(Error::Unpaired));
    assert_eq!(stand.heard().len(), 1);
    tokens.pair(Environment::Development, "fresh").expect("pairs again");
    cloud.query(Priority::Control, "Command", &[]).expect("queries");
    assert_eq!(token_of(&stand.heard()[1].target), "fresh");
}

#[test]
fn queries_follow_their_pages_and_lookups_leave_out_missing_records() {
    let stand = Stand::new();
    let tokens = paired("pages", "t");
    let cloud = cloud(&stand, &tokens);
    let record = |name: &str| json!({ "recordName": name, "recordType": "Command", "fields": { "seen": { "value": 1, "type": "DOUBLE" } } });
    stand.answer(
        200,
        &[],
        json!({ "records": [record("a")], "continuationMarker": "more" }),
    );
    stand.answer(200, &[], json!({ "records": [record("b")] }));
    stand.answer(
        200,
        &[],
        json!({ "records": [record("c"), { "recordName": "d", "serverErrorCode": "NOT_FOUND" }] }),
    );
    let found = cloud.query(Priority::Control, "Command", &[]).expect("queries");
    assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    let looked = cloud
        .lookup(Priority::Control, &["c".to_owned(), "d".to_owned()], &["seen"])
        .expect("looks up");
    assert_eq!(looked.len(), 1);
    assert_eq!(looked[0].fields, vec![("seen".to_owned(), Value::Number(1.0))]);
    assert_eq!(stand.heard()[1].body["continuationMarker"], "more");
    assert_eq!(cloud.stats().control.fetched, 3);
}

#[test]
fn a_twin_the_container_refuses_is_saved_plainly() {
    let stand = Stand::new();
    let tokens = paired("twin", "t");
    let cloud = cloud(&stand, &tokens);
    stand.answer(
        200,
        &[],
        json!({ "records": [{ "recordName": "r", "serverErrorCode": "BAD_REQUEST" }] }),
    );
    let fields = vec![(
        "thread".to_owned(),
        Value::Private {
            text: "x".into(),
            sealed: true,
        },
    )];
    cloud
        .save_all(Priority::State, &[("Thread".into(), "r".into(), fields.clone())])
        .expect("saves");
    cloud
        .save_all(Priority::State, &[("Thread".into(), "r".into(), fields)])
        .expect("saves");
    let heard = stand.heard();
    let operation = |n: usize| heard[n].body["operations"][0].clone();
    assert_eq!(operation(0)["operationType"], "forceUpdate");
    assert_eq!(operation(0)["record"]["fields"]["threadSealed"]["isEncrypted"], true);
    assert_eq!(operation(1)["record"]["fields"]["thread"]["value"], "x");
    assert!(
        operation(2)["record"]["fields"].get("threadSealed").is_none(),
        "plain for a while"
    );
}

#[test]
fn a_busy_answer_holds_the_next_request_back_as_long_as_it_asks() {
    let stand = Stand::new();
    let tokens = paired("busy", "t");
    let cloud = cloud(&stand, &tokens);
    stand.answer(
        503,
        &[],
        json!({ "serverErrorCode": "TRY_AGAIN_LATER", "retryAfter": 1 }),
    );
    assert!(matches!(
        cloud.query(Priority::Control, "Command", &[]),
        Err(Error::Failed(_))
    ));
    let started = Instant::now();
    cloud.query(Priority::Control, "Command", &[]).expect("queries");
    assert!(started.elapsed() >= Duration::from_millis(900));
    assert_eq!(cloud.stats().control.busy, 1);
    assert!(
        matches!(cloud.pairing(), Pairing::Paired(_)),
        "busy is no reason to pair again"
    );
}

#[test]
fn a_lookup_downloads_the_asset_fields_it_names_and_leaves_out_the_others() {
    let stand = Stand::new();
    let tokens = paired("assets", "t");
    let cloud = cloud(&stand, &tokens);
    let url = format!("{}/asset/${{f}}", stand.base);
    stand.answer(
        200,
        &[],
        json!({ "records": [{
            "recordName": "cmd-1",
            "recordType": "Command",
            "fields": {
                "image0": { "value": { "downloadURL": url, "size": 6 }, "type": "ASSETID" },
                "image1": { "value": { "downloadURL": url, "size": 6 }, "type": "ASSETID" },
            }
        }] }),
    );
    stand.answer(200, &[], json!("jpeg"));
    let found = cloud
        .lookup(Priority::Control, &["cmd-1".to_owned()], &["image0"])
        .expect("looks up");
    let heard = stand.heard();
    assert_eq!(heard.len(), 2, "one lookup and one download");
    assert_eq!(heard[1].target, "/asset/asset");
    let [(key, Value::Asset(path))] = found[0].fields.as_slice() else {
        panic!("not one asset: {:?}", found[0].fields);
    };
    assert_eq!(key, "image0");
    assert_eq!(ide_cloud::take_asset(path).expect("reads the copy"), b"\"jpeg\"");
    assert!(!path.exists());
}

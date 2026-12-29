use std::io::Write;

use ide_agent::stub::{Answer, Stub};
use ide_agent::{ApiKey, Endpoint, ProviderKind};

use super::*;

const SECRET: &str = "one-time";
const KEY: &str = "the-real-key";
const ALLOWANCE: Allowance = Allowance {
    requests: 10,
    tokens: 1000,
};
const EVENTS: &str = concat!(
    "event: message_start\ndata: {\"message\":{\"usage\":{\"input_tokens\":40,\"output_tokens\":1}}}\n\n",
    "data: {\"usage\":{\"output_tokens\":2}}\n\n",
);

fn access(base: &str) -> Access {
    Access {
        endpoint: Endpoint::new("a", ProviderKind::AnthropicCompatible, "A", base),
        key: ApiKey::new(KEY),
        model: "m".into(),
    }
}

fn exit_to(stub: &Stub, allowance: Allowance) -> Exit {
    Exit::open(
        access(&stub.url()),
        (Dialect::Messages, None),
        allowance,
        SECRET.into(),
        None,
    )
    .unwrap()
}

/// What `exit` answers to `request`.
fn sent(exit: &Exit, request: &str) -> String {
    fn over(mut line: impl Read + Write, request: &str) -> String {
        line.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        line.read_to_string(&mut answer).unwrap();
        answer
    }
    match exit.door() {
        Door::Port(port) => over(TcpStream::connect((Ipv4Addr::LOCALHOST, *port)).unwrap(), request),
        Door::Socket(path) => over(UnixStream::connect(path).unwrap(), request),
    }
}

fn post(path: &str, headers: &str, body: &str) -> String {
    let length = body.len();
    format!("POST {path} HTTP/1.1\r\nhost: x\r\n{headers}\r\ncontent-length: {length}\r\n\r\n{body}")
}

/// A request as an agent of this session sends it.
fn asked(exit: &Exit) -> String {
    let headers = format!("x-api-key: {SECRET}");
    sent(exit, &post("/v1/messages", &headers, r#"{"model":"m","messages":[]}"#))
}

#[test]
fn an_answer_comes_through_with_the_real_key_and_nothing_else_of_the_agents() {
    let stub = Stub::start(|_| Answer::events(EVENTS)).unwrap();
    let folder = ide_core::testing::scratch("exit");
    let socket = folder.join("s");
    let over_socket = Exit::open(
        access(&stub.url()),
        (Dialect::Messages, None),
        ALLOWANCE,
        SECRET.into(),
        Some(&socket),
    );
    for exit in [exit_to(&stub, ALLOWANCE), over_socket.unwrap()] {
        let headers = format!(
            "authorization: Bearer {SECRET}\r\ncookie: c=1\r\nx-other: o\r\nanthropic-beta: one-2026,two\r\nproxy-authorization: p"
        );
        let body = r#"{"model":"m","messages":[],"mcp_servers":[]}"#;
        let answer = sent(&exit, &post("/v1/messages?beta=true", &headers, body));
        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
        assert!(
            answer.contains("message_start") && answer.ends_with("\r\n0\r\n\r\n"),
            "{answer}"
        );
        assert!(!answer.contains(KEY));

        let seen = stub.seen().pop().unwrap();
        assert_eq!((seen.method.as_str(), seen.path.as_str()), ("POST", "/v1/messages"));
        assert_eq!(seen.header("x-api-key"), Some(KEY));
        assert_eq!(seen.header("authorization"), Some(format!("Bearer {KEY}").as_str()));
        assert_eq!(seen.header("anthropic-beta"), Some("one-2026,two"));
        for dropped in ["cookie", "x-other", "proxy-authorization"] {
            assert_eq!(seen.header(dropped), None, "{dropped}");
        }
        assert_eq!(seen.json(), json!({"model": "m", "messages": []}));
        let spent = Spent {
            requests: 1,
            input: 40,
            output: 2,
            uncounted: 0,
        };
        assert_eq!((exit.spent(), exit.fault()), (spent, None));
    }
}

#[test]
fn whatever_is_no_request_to_the_model_reaches_nobody() {
    let stub = Stub::start(|_| Answer::events(EVENTS)).unwrap();
    let exit = exit_to(&stub, ALLOWANCE);
    let own = format!("x-api-key: {SECRET}");
    let body = r#"{"model":"m","messages":[]}"#;
    for (what, request, status) in [
        ("no secret", post("/v1/messages", "a: b", body), 403),
        ("a wrong secret", post("/v1/messages", "x-api-key: one-timf", body), 403),
        ("part of the secret", post("/v1/messages", "x-api-key: one", body), 403),
        ("an empty secret", post("/v1/messages", "x-api-key:", body), 403),
        ("another path", post("/v1/files", &own, body), 403),
        ("another protocol", post("/v1/responses", &own, body), 403),
        ("a path up", post("/v1/messages/../files", &own, body), 403),
        ("another host", post("http://evil.example/v1/messages", &own, body), 400),
        (
            "another model",
            post("/v1/messages", &own, r#"{"model":"n","messages":[]}"#),
            403,
        ),
        ("no JSON", post("/v1/messages", &own, "\u{0}{"), 403),
        (
            "another method",
            format!("DELETE /v1/messages HTTP/1.1\r\n{own}\r\n\r\n"),
            403,
        ),
    ] {
        let answer = sent(&exit, &request);
        assert!(answer.starts_with(&format!("HTTP/1.1 {status} ")), "{what}: {answer}");
    }
    let list = sent(&exit, &format!("GET /v1/models HTTP/1.1\r\n{own}\r\n\r\n"));
    assert!(list.contains(r#""id":"m""#), "{list}");
    assert!(stub.seen().is_empty());
    assert_eq!(exit.spent(), Spent::default());
}

#[test]
fn a_redirect_is_not_followed() {
    let elsewhere = Stub::start(|_| Answer::events(EVENTS)).unwrap();
    let to = format!("{}/v1/messages", elsewhere.url());
    let stub = Stub::start(move |_| Answer::json(307, &json!({})).with_header("location", &to)).unwrap();
    let exit = exit_to(&stub, ALLOWANCE);
    let answer = asked(&exit);
    assert!(answer.starts_with("HTTP/1.1 502 "), "{answer}");
    assert!(
        !answer.contains("location") && !answer.contains(&elsewhere.url()),
        "{answer}"
    );
    assert_eq!((stub.seen().len(), elsewhere.seen().len()), (1, 0));
    assert_eq!(exit.fault(), Some(Fault::Redirect));
}

#[test]
fn a_session_ends_at_its_allowance() {
    let stub = Stub::start(|_| Answer::events(EVENTS)).unwrap();
    for allowance in [
        Allowance {
            requests: 2,
            ..ALLOWANCE
        },
        Allowance {
            tokens: 80,
            ..ALLOWANCE
        },
    ] {
        let before = stub.seen().len();
        let exit = exit_to(&stub, allowance);
        let statuses = [(); 3].map(|()| asked(&exit).get(9..12).map(str::to_owned));
        assert_eq!(statuses, ["200", "200", "403"].map(|status| Some(status.to_owned())));
        assert_eq!(stub.seen().len() - before, 2);
        assert_eq!((exit.spent().requests, exit.fault()), (2, Some(Fault::Allowance)));
    }
}

#[test]
fn a_failure_is_passed_on_but_never_with_the_key() {
    let failing = |status: u16, message: String| {
        let answer = Answer::json(status, &json!({"error": {"message": message}}));
        let stub = Stub::start(move |_| answer.clone()).unwrap();
        let exit = exit_to(&stub, ALLOWANCE);
        let said = asked(&exit);
        assert!(said.starts_with(&format!("HTTP/1.1 {status} ")), "{said}");
        assert_eq!(exit.fault(), Some(Fault::Provider(status)));
        assert_eq!(exit.spent().uncounted, 1);
        said
    };
    assert!(failing(400, "prompt is too long".into()).contains("prompt is too long"));
    assert!(!failing(500, format!("no {KEY}")).contains(KEY));
    assert!(!failing(401, "wrong key: the-****-key".into()).contains("****"));
}

#[test]
fn a_dropped_exit_is_shut_also_in_the_middle_of_an_answer() {
    let slow = "data: {}\n\n".repeat(100);
    let stub = Stub::start(move |_| Answer::events_slowly(&slow, Duration::from_millis(200))).unwrap();
    let exit = exit_to(&stub, ALLOWANCE);
    let Door::Port(port) = *exit.door() else {
        panic!("a port")
    };
    let mut line = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    let request = post(
        "/v1/messages",
        &format!("x-api-key: {SECRET}"),
        r#"{"model":"m","messages":[]}"#,
    );
    line.write_all(request.as_bytes()).unwrap();
    let mut first = [0; 16];
    line.read_exact(&mut first).unwrap();
    let begun = Instant::now();
    drop(exit);
    let mut rest = String::new();
    // The connection may close hard.
    let _ = line.read_to_string(&mut rest);
    assert!(begun.elapsed() < Duration::from_secs(10));
    assert!(!rest.ends_with("0\r\n\r\n"), "it does not pass for a whole answer");
}

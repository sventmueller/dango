use std::io::Cursor;

use ide_net::Download;

use super::*;

type Heard = (Vec<(String, String)>, Value);
type Answer = (u16, Vec<(&'static str, &'static str)>, String);

/// A service that answers by a function and keeps what it was sent.
struct Service<F> {
    answer: F,
    heard: Mutex<Vec<Heard>>,
}

impl<F: Fn(&Value, &dyn Fn(&str) -> Option<String>) -> io::Result<Answer> + Send + Sync> Net for Service<F> {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn once(&self, request: &Request) -> io::Result<Reply> {
        let body: Value = serde_json::from_slice(request.body)?;
        let header = |name: &str| {
            let found = request.headers.iter().find(|(own, _)| own.eq_ignore_ascii_case(name));
            found.map(|(_, value)| value.clone())
        };
        let (status, headers, text) = (self.answer)(&body, &header)?;
        self.heard.lock().unwrap().push((request.headers.to_vec(), body));
        Ok(Reply {
            status,
            headers: headers
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            length: None,
            body: Box::new(Cursor::new(text.into_bytes())),
        })
    }
}

fn service<F: Fn(&Value, &dyn Fn(&str) -> Option<String>) -> io::Result<Answer> + Send + Sync>(
    answer: F,
) -> Service<F> {
    Service {
        answer,
        heard: Mutex::default(),
    }
}

fn result(body: &Value, result: Value) -> Answer {
    let text = json!({"jsonrpc": "2.0", "id": body["id"], "result": result}).to_string();
    (200, vec![("content-type", "application/json")], text)
}

fn error(body: &Value, status: u16, code: i64) -> Answer {
    let text = json!({"jsonrpc": "2.0", "id": body["id"], "error": {"code": code, "message": "no"}}).to_string();
    (status, vec![("content-type", "application/json")], text)
}

fn tool(name: &str) -> Listed {
    let schema = json!({"type": "object", "properties": {"region": {"type": "string", "x-mcp-header": "Region"}}});
    Listed {
        name: name.into(),
        title: None,
        description: String::new(),
        schema,
        says_it_reads: false,
    }
}

const URL: &str = "https://mcp.example/mcp";

#[test]
fn a_server_of_the_present_generation_needs_no_handshake() {
    let service = service(|body, header| {
        assert_eq!(header("mcp-protocol-version").as_deref(), Some(MODERN));
        assert_eq!(header("mcp-method").as_deref(), body["method"].as_str());
        assert_eq!(body["params"]["_meta"][format!("{META}/protocolVersion")], MODERN);
        Ok(match body["method"].as_str().unwrap() {
            "server/discover" => result(body, json!({"supportedVersions": [MODERN]})),
            _ => {
                let message = json!({"jsonrpc": "2.0", "id": body["id"], "result": {
                    "resultType": "complete", "content": [{"type": "text", "text": "done"}]}});
                let stream = format!(
                    ": alive\r\n\r\ndata: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}\r\n\r\ndata: {message}\r\n\r\n"
                );
                (200, vec![("content-type", "text/event-stream")], stream)
            }
        })
    });
    let client = Client::new(&service, URL, vec![("Authorization".into(), "Bearer t".into())]);
    let done = client.call(&tool("run"), &json!({"region": "eu"})).unwrap();
    assert_eq!(done.parts, [Part::Text("done".into())]);
    let heard = service.heard.lock().unwrap();
    let (sent, _) = heard.last().unwrap();
    for (name, value) in [
        ("Mcp-Name", "run"),
        ("Mcp-Param-Region", "eu"),
        ("Authorization", "Bearer t"),
    ] {
        assert!(sent.contains(&(name.into(), value.into())), "{name}");
    }
}

/// A server of an earlier generation, which knows session `s1` until it forgot it, then `s2`.
fn older(body: &Value, session: Option<String>, forgot: bool) -> Answer {
    let current = if forgot { "s2" } else { "s1" };
    match (body["method"].as_str().unwrap(), session.as_deref()) {
        ("initialize", _) => {
            let (status, mut headers, text) = result(body, json!({"protocolVersion": "2025-06-18"}));
            headers.push(("mcp-session-id", current));
            (status, headers, text)
        }
        ("notifications/initialized", Some(_)) => (202, vec![], String::new()),
        (_, None) => (400, vec![], "Bad Request: no session".into()),
        (_, Some(given)) if given != current => (404, vec![], String::new()),
        ("tools/list", _) if body["params"].get("cursor").is_none() => result(
            body,
            json!({"tools": [{"name": "a", "inputSchema": {}}], "nextCursor": "2"}),
        ),
        ("tools/list", _) => result(
            body,
            json!({"tools": [{"name": "b", "annotations": {"readOnlyHint": true}}, {"title": "nameless"}]}),
        ),
        _ => result(body, json!({"content": [], "structuredContent": {"n": 1}})),
    }
}

#[test]
fn an_older_server_is_greeted_and_greeted_anew_once_it_forgot_the_session() {
    let forgot = std::sync::atomic::AtomicBool::new(false);
    let service = service(|body, header| Ok(older(body, header("mcp-session-id"), forgot.load(Ordering::SeqCst))));
    let client = Client::new(&service, URL, Vec::new());
    let tools = client.tools().unwrap();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| (tool.name.as_str(), tool.says_it_reads))
        .collect();
    assert_eq!(names, [("a", false), ("b", true)]);
    forgot.store(true, Ordering::SeqCst);
    let done = client.call(&tools[0], &json!({})).unwrap();
    assert_eq!(done.parts, [Part::Text(r#"{"n":1}"#.into())]);
    let heard = service.heard.lock().unwrap();
    let greetings = heard.iter().filter(|(_, body)| body["method"] == "initialize").count();
    assert_eq!(greetings, 2);
    let version = ("MCP-Protocol-Version".to_owned(), "2025-06-18".to_owned());
    assert!(heard.last().unwrap().0.contains(&version));
}

#[test]
fn how_a_call_failed_tells_whether_it_may_come_again() {
    let after = |answer: fn(&Value) -> io::Result<Answer>| {
        let service = service(move |body, _| match body["method"].as_str() {
            Some("server/discover") => Ok(result(body, json!({}))),
            _ => answer(body),
        });
        Client::new(&service, URL, Vec::new())
            .call(&tool("t"), &json!({}))
            .unwrap_err()
    };
    assert!(matches!(
        after(|_| Err(io::ErrorKind::ConnectionReset.into())),
        Failure::Unclear(_)
    ));
    assert!(matches!(
        after(|_| Ok((502, vec![], String::new()))),
        Failure::Unclear(_)
    ));
    let cut = |_: &Value| {
        Ok((
            200,
            vec![("content-type", "text/event-stream")],
            "data: {\"id\":".into(),
        ))
    };
    assert!(matches!(after(cut), Failure::Unclear(_)));
    for id in [json!(999), json!("1"), Value::Null] {
        let service = service(move |body, _| match body["method"].as_str() {
            Some("server/discover") => Ok(result(body, json!({}))),
            _ => Ok(result(&json!({"id": id}), json!({"content": []}))),
        });
        let other = Client::new(&service, URL, Vec::new()).call(&tool("t"), &json!({}));
        assert!(matches!(other, Err(Failure::Malformed(_))), "{other:?}");
    }
    assert!(matches!(
        after(|_| Ok(error(&json!({"id": 999}), 200, -32602))),
        Failure::Malformed(_)
    ));
    assert_eq!(
        after(|_| Ok(error(&json!({}), 200, -32700))),
        Failure::Refused("no".into()),
        "an error may not know the id"
    );
    assert_eq!(
        after(|body| Ok(error(body, 200, -32602))),
        Failure::Refused("no".into())
    );
    assert_eq!(
        after(|_| Ok((429, vec![("retry-after", "7")], String::new()))),
        Failure::Busy(Some(7))
    );
    assert!(matches!(
        after(|_| Ok((307, vec![("location", "https://b.example")], String::new()))),
        Failure::Refused(_)
    ));
    let scope = |_: &Value| {
        let wants = "Bearer error=\"insufficient_scope\", scope=\"w\"";
        Ok((403, vec![("www-authenticate", wants)], String::new()))
    };
    assert!(matches!(after(scope), Failure::Scope(challenge) if challenge.scope.as_deref() == Some("w")));
}

#[test]
fn a_wish_for_a_sign_in_is_told_before_any_greeting() {
    let service = service(|_, _| {
        let wants = "Bearer resource_metadata=\"https://mcp.example/m\"";
        Ok((401, vec![("www-authenticate", wants)], String::new()))
    });
    let failed = Client::new(&service, URL, Vec::new()).tools().unwrap_err();
    assert!(matches!(failed, Failure::SignIn(wants) if wants.metadata.as_deref() == Some("https://mcp.example/m")));
    assert_eq!(service.heard.lock().unwrap().len(), 1);
}

/// Whether this client still speaks with a real service, in both generations of the protocol.
#[test]
#[ignore = "asks a public service over the network"]
fn a_real_service_lists_its_tools_in_both_generations() {
    let net = ide_net::Outward::new("test", ide_net::Reaches::Public, std::time::Duration::from_secs(30));
    let modern = Client::new(&net, "https://mcp.context7.com/mcp", Vec::new());
    assert_eq!(modern.era().unwrap(), Era::Modern);
    let older = Client::new(&net, "https://mcp.context7.com/mcp", Vec::new());
    let era = older.greet().unwrap();
    assert!(matches!(era, Era::Handshake { .. }));
    *older.known() = Some(era);
    for client in [&modern, &older] {
        let tools = client.tools().unwrap();
        let find = tools.iter().find(|tool| tool.name == "resolve-library-id").unwrap();
        let done = client
            .call(find, &json!({"query": "routing", "libraryName": "React"}))
            .unwrap();
        assert!(!done.failed && !done.parts.is_empty());
    }
}

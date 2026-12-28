//! The requests a page's scripts made since it loaded, and those the agent answers in the server's place.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt::Write;

use super::Fault;
use super::json;
use super::page::{Script, cut};

const SCRIPT: &str = include_str!("network.js");
/// The handler's name in `network.js`.
pub(super) const HANDLER: &str = "agentNetwork";
/// The most parts of one message.
pub(super) const PARTS: usize = 8;
const KEPT: usize = 200;
const LENGTH: usize = 20_100;
const URL: usize = 2000;
/// The most answers an agent gives at once, and the longest of them.
const MOCKS: usize = 50;
const ANSWER: usize = 1 << 20;

/// An answer an agent gives in a server's place to the requests of a page's scripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mock {
    /// A part of the address, or the whole with `*` for any text.
    pub url: String,
    /// Any method where it is empty.
    pub method: String,
    pub status: u16,
    pub content_type: String,
    pub body: String,
    /// Fails the request instead.
    pub block: bool,
}

/// Takes `mock` among `mocks`, before those that are there, in place of one for the same requests; why not otherwise.
pub(super) fn add(mocks: &mut Vec<Mock>, mock: Mock) -> Result<(), Fault> {
    if mock.url.is_empty() {
        return Err(Fault::Page("give a part of the address in `url`".to_string()));
    }
    if !(200..=599).contains(&mock.status) {
        return Err(Fault::Page("the status must be from 200 to 599".to_string()));
    }
    if mock.body.len() > ANSWER {
        return Err(Fault::Page("the body has more than 1 MB".to_string()));
    }
    mocks.retain(|other| (&other.url, &other.method) != (&mock.url, &mock.method));
    if mocks.len() == MOCKS {
        return Err(Fault::Page(format!("there are {MOCKS} already; clear them first")));
    }
    mocks.insert(0, mock);
    Ok(())
}

pub(super) fn listed(mocks: &[Mock]) -> String {
    let lines = mocks.iter().map(|mock| {
        let method = if mock.method.is_empty() { "any" } else { &mock.method };
        if mock.block {
            format!("{method} {} -> blocked", mock.url)
        } else {
            let (status, kind, length) = (mock.status, &mock.content_type, mock.body.len());
            format!("{method} {} -> {status} {kind}, {length} bytes", mock.url)
        }
    });
    let lines: Vec<_> = lines.collect();
    if lines.is_empty() {
        "No request is answered in the server's place.".to_string()
    } else {
        lines.join("\n")
    }
}

fn rules(mocks: &[Mock]) -> String {
    json::list(mocks.iter().map(|mock| {
        format!(
            r#"{{"url":{},"method":{},"status":{},"type":{},"body":{},"block":{}}}"#,
            json::quoted(&mock.url),
            json::quoted(&mock.method.to_ascii_uppercase()),
            mock.status,
            json::quoted(&mock.content_type),
            json::quoted(&mock.body),
            mock.block,
        )
    }))
}

/// The script every page starts with.
pub(super) fn script(mocks: &[Mock]) -> String {
    SCRIPT.replacen("/*RULES*/", &rules(mocks), 1)
}

/// Gives the page that shows the answers too.
pub(super) fn update(mocks: &[Mock]) -> Script {
    Script {
        source: format!("window.agentRules?.({}); return '+';", rules(mocks)).into(),
        arguments: Vec::new(),
        in_page: true,
    }
}

#[derive(Debug, Default)]
struct Request {
    number: u64,
    /// The page's id of it.
    id: String,
    method: String,
    url: String,
    headers: String,
    body: String,
    milliseconds: String,
    outcome: Option<Outcome>,
}

#[derive(Debug)]
enum Outcome {
    Answer {
        status: String,
        kind: String,
        headers: String,
        body: String,
        note: String,
    },
    Failed(String),
}

/// The last requests of a page.
#[derive(Default)]
pub(super) struct Traffic {
    requests: RefCell<VecDeque<Request>>,
    count: Cell<u64>,
    /// The status the page itself came with.
    page: Cell<Option<isize>>,
}

impl Traffic {
    /// Keeps what a message of the script says: its kind, the request's id and what belongs to it.
    pub(super) fn hear(&self, parts: &[String]) {
        let part = |at: usize| parts.get(at).map(|part| cut(part, LENGTH)).unwrap_or_default();
        let mut requests = self.requests.borrow_mut();
        let known = |request: &&mut Request| request.id == part(1) && request.outcome.is_none();
        match parts.first().map(String::as_str) {
            Some("begin") => {
                self.count.set(self.count.get() + 1);
                if requests.len() == KEPT {
                    requests.pop_front();
                }
                requests.push_back(Request {
                    number: self.count.get(),
                    id: part(1),
                    method: cut(&part(2), 20),
                    url: cut(&part(3), URL),
                    headers: part(4),
                    body: part(5),
                    ..Request::default()
                });
            }
            Some("end") => {
                if let Some(request) = requests.iter_mut().find(known) {
                    request.milliseconds = cut(&part(3), 20);
                    request.outcome = Some(Outcome::Answer {
                        status: cut(&part(2), 20),
                        kind: cut(&part(4), 200),
                        headers: part(5),
                        body: part(6),
                        note: parts.get(7).map(|note| cut(note, 200)).unwrap_or_default(),
                    });
                }
            }
            Some("fail") => {
                if let Some(request) = requests.iter_mut().find(known) {
                    request.milliseconds = cut(&part(2), 20);
                    request.outcome = Some(Outcome::Failed(cut(&part(3), 500)));
                }
            }
            _ => {}
        }
    }

    /// The page came with `status`, where its server said one.
    pub(super) fn arrives(&self, status: Option<isize>) {
        self.page.set(status);
    }

    pub(super) fn clear(&self) {
        self.requests.borrow_mut().clear();
    }

    /// The requests whose address holds `filter`, with the page's own `resources` after them.
    pub(super) fn text(&self, url: &str, filter: &str, resources: &str) -> String {
        let page = (self.page.get()).map(|status| format!("page {status} {}", cut(url, URL)));
        let requests = self.requests.borrow();
        let asked = requests.iter().map(Request::line);
        let lines: Vec<String> = (page.into_iter())
            .chain(asked)
            .chain(resources.lines().map(str::to_owned))
            .filter(|line| line.contains(filter))
            .collect();
        if lines.is_empty() {
            return "(no requests since the page loaded)".to_string();
        }
        lines.join("\n")
    }

    /// All of request `number`.
    pub(super) fn whole(&self, number: &str) -> Option<String> {
        let number = number.trim().trim_start_matches('r');
        let requests = self.requests.borrow();
        requests
            .iter()
            .find(|request| request.number.to_string() == number)
            .map(Request::whole)
    }
}

impl Request {
    fn line(&self) -> String {
        let outcome = match &self.outcome {
            None => "still waits".to_string(),
            Some(Outcome::Failed(why)) => format!("failed: {why}"),
            Some(Outcome::Answer { status, note, .. }) if note.is_empty() => status.clone(),
            Some(Outcome::Answer { status, note, .. }) => format!("{status}, {note}"),
        };
        let time = if self.milliseconds.is_empty() {
            String::new()
        } else {
            format!(" ({} ms)", self.milliseconds)
        };
        format!("[r{}] {} {} -> {outcome}{time}", self.number, self.method, self.url)
    }

    fn whole(&self) -> String {
        let mut told = self.line();
        let mut add = |title: &str, text: &str| {
            if !text.is_empty() {
                // Writing to a string cannot fail.
                let _ = write!(told, "\n\n{title}:\n{text}");
            }
        };
        add("Request headers set by the page", &self.headers);
        add("Request body", &self.body);
        if let Some(Outcome::Answer {
            kind, headers, body, ..
        }) = &self.outcome
        {
            add("Response headers", headers);
            add("Response body", body);
            if body.is_empty() {
                add(
                    "Response body",
                    &format!("(not kept: empty, large, a stream or no text; type {kind})"),
                );
            }
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hear(traffic: &Traffic, parts: &[&str]) {
        traffic.hear(&parts.iter().map(|part| (*part).to_owned()).collect::<Vec<_>>());
    }

    fn mock(url: &str) -> Mock {
        Mock {
            url: url.into(),
            method: String::new(),
            status: 200,
            content_type: "application/json".into(),
            body: "{}".into(),
            block: false,
        }
    }

    #[test]
    fn a_request_is_listed_with_its_answer_and_read_whole_by_its_number() {
        let traffic = Traffic::default();
        hear(
            &traffic,
            &["begin", "a-1", "POST", "http://localhost/api", "x: 1", "in"],
        );
        assert!(traffic.text("", "", "").ends_with("still waits"));
        hear(&traffic, &["end", "a-1", "500", "12", "text/plain", "y: 2", "out"]);
        traffic.arrives(Some(200));
        let all = traffic.text("http://localhost/", "", "img http://localhost/a.png (3 ms)");
        assert_eq!(
            all,
            "page 200 http://localhost/\n[r1] POST http://localhost/api -> 500 (12 ms)\nimg http://localhost/a.png (3 ms)"
        );
        assert_eq!(traffic.text("http://localhost/", "api", "").lines().count(), 1);
        let whole = traffic.whole("r1").unwrap();
        for part in ["x: 1", "in", "y: 2", "out"] {
            assert!(whole.contains(part), "{whole}");
        }
        assert_eq!(traffic.whole("r2"), None);
    }

    #[test]
    fn a_page_cannot_fill_the_memory_nor_answer_twice() {
        let traffic = Traffic::default();
        for number in 0..KEPT + 5 {
            hear(
                &traffic,
                &[
                    "begin",
                    &number.to_string(),
                    "GET",
                    &"u".repeat(9000),
                    "",
                    &"b".repeat(90_000),
                ],
            );
        }
        let requests = traffic.requests.borrow();
        assert_eq!(requests.len(), KEPT);
        assert!(
            requests
                .iter()
                .all(|request| request.url.len() < URL + 9 && request.body.len() < LENGTH + 9)
        );
        drop(requests);
        let last = (KEPT + 4).to_string();
        hear(&traffic, &["fail", &last, "1", "gone"]);
        hear(&traffic, &["end", &last, "200"]);
        assert!(traffic.text("", "", "").ends_with("failed: gone (1 ms)"));
        hear(&traffic, &["nonsense"]);
        hear(&traffic, &[]);
    }

    #[test]
    fn a_newer_answer_goes_before_and_takes_the_place_of_one_for_the_same() {
        let mut mocks = vec![mock("/api")];
        add(&mut mocks, mock("/api/user")).unwrap();
        let blocked = Mock {
            block: true,
            ..mock("/api")
        };
        add(&mut mocks, blocked).unwrap();
        assert_eq!(
            listed(&mocks),
            "any /api -> blocked\nany /api/user -> 200 application/json, 2 bytes"
        );
        assert!(add(&mut mocks, mock("")).is_err());
        assert!(
            add(
                &mut mocks,
                Mock {
                    status: 99,
                    ..mock("x")
                }
            )
            .is_err()
        );
    }

    #[test]
    fn an_answer_cannot_leave_its_place_in_the_script() {
        let mut odd = mock("\"}]);alert(1)//");
        odd.body = "</script>\n\"".into();
        let script = script(&[odd]);
        assert!(script.contains(r#"[{"url":"\"}]);alert(1)//","method":"","status":200"#));
        assert!(script.contains(r#""body":"\u003c/script>\u000a\"""#));
        assert!(
            script.trim_end().ends_with(r#""block":false}]);"#),
            "{}",
            &script[script.len() - 80..]
        );
    }
}

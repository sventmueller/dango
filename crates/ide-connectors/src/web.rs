//! A web service without an MCP server: three actions of the app's own that send single requests below the address the
//! user typed, and nowhere else.

use std::collections::BTreeMap;
use std::io::Read;

use ide_net::{Net, Request, never_sent};
use serde_json::{Value, json};

use crate::address::split;
use crate::mcp::{Challenge, Failure, Listed, Outcome, Part, Peer};
use crate::recipe::{Action, Class, Field};

/// The most of an answer that is read.
const MOST: u64 = 4 * 1024 * 1024;

pub(crate) const READ: &str = "read";
pub(crate) const WRITE: &str = "write";
pub(crate) const DELETE: &str = "delete";

pub(crate) struct Web<'a> {
    pub net: &'a dyn Net,
    /// What every request goes below.
    pub address: &'a str,
    pub headers: Vec<(String, String)>,
}

/// The actions of every web service.
pub(crate) fn actions() -> Vec<Action> {
    listed().into_iter().map(judged).collect()
}

fn judged(listed: Listed) -> Action {
    let class = match listed.name.as_str() {
        READ => Class::Read,
        WRITE => Class::Write,
        _ => Class::Delete,
    };
    let others = |name: &str| (name.to_owned(), Field::Others);
    Action {
        class,
        private: true,
        foreign: true,
        fields: BTreeMap::from([
            others("path"),
            others("query"),
            ("method".to_owned(), Field::Plain),
            ("body".to_owned(), Field::Text),
        ]),
        trigger: None,
        judged: true,
        name: listed.name,
        title: listed.title,
        description: listed.description,
        schema: listed.schema,
    }
}

fn listed() -> Vec<Listed> {
    let action = |name: &str, description: &str, more: Value| {
        let mut properties = json!({
            "path": {"type": "string", "description": "The path below the service's address, such as `/items/4`, without a query"},
            "query": {"type": "object", "additionalProperties": {"type": ["string", "number", "boolean"]}},
        });
        let mut required = vec!["path"];
        if let (Some(all), Some(more)) = (properties.as_object_mut(), more.as_object()) {
            all.extend(more.clone());
            if more.contains_key("method") {
                required.push("method");
            }
        }
        Listed {
            name: name.to_owned(),
            title: None,
            description: description.to_owned(),
            schema: json!({
                "type": "object",
                "required": required,
                "additionalProperties": false,
                "properties": properties,
            }),
            says_it_reads: name == READ,
        }
    };
    let method = json!({"method": {"enum": ["POST", "PUT", "PATCH"]}, "body": {"description": "Sent as JSON"}});
    vec![
        action(READ, "Sends a GET request to the web service", json!({})),
        action(WRITE, "Sends a POST, PUT or PATCH request to the web service", method),
        action(DELETE, "Sends a DELETE request to the web service", json!({})),
    ]
}

impl Web<'_> {
    /// The whole address of `path`, which may not lead out from below the service's.
    fn url(&self, path: &str, query: &Value) -> Result<String, Failure> {
        let refused = || Failure::Refused(format!("{path} is no path below {}", self.address));
        let (origin, base) = split(self.address).ok_or_else(refused)?;
        let is_plain = |letter: char| letter.is_ascii_graphic() && !matches!(letter, '?' | '#' | '\\');
        let climbs = |part: &str| {
            let part = ide_oauth::decode(part);
            part.split(['/', '\\']).any(|part| matches!(part, "." | ".."))
        };
        if !path.chars().all(is_plain) || path.contains("//") || path.split('/').any(climbs) {
            return Err(refused());
        }
        let mut url = format!(
            "{origin}{}/{}",
            base.trim_end_matches('/'),
            path.trim_start_matches('/')
        );
        let mut fields: Vec<_> = query.as_object().into_iter().flatten().collect();
        fields.sort_by_key(|(name, _)| *name);
        for (index, (name, value)) in fields.into_iter().enumerate() {
            let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            url.push(if index == 0 { '?' } else { '&' });
            url.push_str(&format!("{}={}", ide_oauth::encode(name), ide_oauth::encode(&value)));
        }
        Ok(url)
    }

    fn send(&self, method: &str, url: &str, body: Option<&Value>) -> Result<Outcome, Failure> {
        let mut headers = self.headers.clone();
        headers.push(("Accept".into(), "application/json, text/*;q=0.9, */*;q=0.5".into()));
        if body.is_some() {
            headers.push(("Content-Type".into(), "application/json".into()));
        }
        let body = body.map(Value::to_string).unwrap_or_default();
        let request = Request {
            method,
            url,
            headers: &headers,
            body: body.as_bytes(),
        };
        let reply = self.net.once(&request).map_err(|error| {
            if never_sent(&error) {
                Failure::NotSent(error.to_string())
            } else {
                Failure::Unclear(error.to_string())
            }
        })?;
        let status = reply.status;
        match status {
            401 => return Err(Failure::SignIn(Challenge::default())),
            500.. => return Err(Failure::Unclear(format!("HTTP {status}"))),
            _ => {}
        }
        let kind = reply.header("content-type").unwrap_or("an unknown type").to_owned();
        let moved = reply
            .header("location")
            .map(|to| format!(" to {to}, which was not followed"));
        let mut bytes = Vec::new();
        let read = reply.body.take(MOST).read_to_end(&mut bytes);
        read.map_err(|error| Failure::Unclear(error.to_string()))?;
        let length = bytes.len();
        let text = String::from_utf8(bytes).unwrap_or_else(|_| format!("[{length} bytes of {kind}]"));
        Ok(Outcome {
            parts: vec![Part::Text(format!(
                "HTTP {status}{}\n{text}",
                moved.unwrap_or_default()
            ))],
            failed: status >= 300,
        })
    }
}

impl Peer for Web<'_> {
    /// Whether the service is there and takes the key.
    fn ready(&self) -> Result<(), Failure> {
        self.send("GET", self.address, None).map(drop)
    }

    fn tools(&self) -> Result<Vec<Listed>, Failure> {
        Ok(listed())
    }

    fn call(&self, tool: &Listed, arguments: &Value) -> Result<Outcome, Failure> {
        let of = |name: &str| arguments.get(name).unwrap_or(&Value::Null);
        let url = self.url(of("path").as_str().unwrap_or_default(), of("query"))?;
        let method = match tool.name.as_str() {
            READ => "GET",
            WRITE => of("method").as_str().unwrap_or("POST"),
            _ => "DELETE",
        };
        self.send(method, &url, Some(of("body")).filter(|body| !body.is_null()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_stays_below_the_address() {
        let web = Web {
            net: &ide_net::Offline,
            address: "https://api.example/v1/",
            headers: Vec::new(),
        };
        let query = json!({"q": "a&b", "n": 2});
        assert_eq!(
            web.url("/items/4", &query).unwrap(),
            "https://api.example/v1/items/4?n=2&q=a%26b"
        );
        for out in [
            "../admin",
            "/a/%2e%2e/b",
            "/a%2f../b",
            "//evil.example",
            "/a?b=c",
            "/a#b",
            "/a\\b",
            "/a b",
            "/.",
        ] {
            assert!(web.url(out, &Value::Null).is_err(), "{out}");
        }
    }

    #[test]
    fn only_a_get_reads() {
        let classes: Vec<_> = actions().into_iter().map(|action| action.class).collect();
        assert_eq!(classes, [Class::Read, Class::Write, Class::Delete]);
        let read = &actions()[0];
        assert_eq!(read.reach(&json!({"path": "/x"})), Field::Others);
    }
}

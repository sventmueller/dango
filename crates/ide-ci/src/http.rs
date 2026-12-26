//! Calls to a service's API: the transport, status codes as typed errors, rate limits and paging.

use ide_core::{IgnoringPoison, LockIgnoringPoison};
use std::sync::Mutex;
use std::time::Duration;

use serde::de::DeserializeOwned;

use crate::error::{Error, Result};

/// The most of a response body that is read; a log longer than this keeps its end.
pub(crate) const BODY_LIMIT: usize = 16 * 1024 * 1024;

/// How many pages a list follows at most.
pub(crate) const MAX_PAGES: usize = 10;

/// An HTTP method the APIs need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Reading.
    Get,
    /// Re-running or cancelling.
    Post,
}

/// A call to an API.
#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    /// The whole URL.
    pub url: String,
    /// The headers, the token among them.
    pub headers: Vec<(String, String)>,
    /// What a POST sends; empty for none.
    pub body: Vec<u8>,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, value)| {
                let shown = if name.eq_ignore_ascii_case("authorization") {
                    "…"
                } else {
                    value.as_str()
                };
                (name.as_str(), shown)
            })
            .collect();
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &headers)
            .field("body", &self.body.len())
            .finish()
    }
}

/// What came back.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Response {
    pub(crate) status: u16,
    /// The headers, names in lower case.
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Response")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .field("body", &self.body.len())
            .finish()
    }
}

impl Response {
    /// The first header called `name`, in any case.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The body as text, with invalid UTF-8 replaced.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// How calls reach the network, so tests can answer them from recordings.
pub trait Transport: Send + Sync {
    /// Sends `request`; an error only when there is no answer at all.
    fn send(&self, request: &Request) -> Result<Response>;
}

/// The network over HTTPS checked against the system's certificates. A request on HTTPS stays on it through its
/// redirects, and redirects keep no `Authorization` header, so a log's download from blob storage gets no token.
pub struct Network {
    service: ide_net::Service,
}

impl Network {
    /// A client with time limits for connecting and reading.
    pub fn new() -> Network {
        Network {
            service: ide_net::Service::new("CI", Duration::from_secs(20), Duration::from_secs(60)),
        }
    }
}

impl Default for Network {
    fn default() -> Network {
        Network::new()
    }
}

impl Transport for Network {
    fn send(&self, request: &Request) -> Result<Response> {
        let post = match request.method {
            Method::Get => None,
            Method::Post => Some(&request.body[..]),
        };
        let answer = self
            .service
            .send(&request.url, &request.headers, post, BODY_LIMIT as u64)
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Response {
            status: answer.status,
            headers: answer.headers,
            body: answer.body,
        })
    }
}

/// Answers from a list of recorded responses by method and URL, and keeps what was asked; for tests. Several answers
/// to one URL come one after the other, and the last one stays.
#[derive(Default)]
pub struct Recorded {
    answers: Mutex<Vec<(Method, String, Response)>>,
    asked: Mutex<Vec<Request>>,
}

impl Recorded {
    pub fn new() -> Recorded {
        Recorded::default()
    }

    pub fn answer(mut self, method: Method, url: &str, status: u16, body: &str, headers: &[(&str, &str)]) -> Recorded {
        let response = Response {
            status,
            headers: headers
                .iter()
                .map(|(n, v)| (n.to_ascii_lowercase(), (*v).to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
        };
        self.answers
            .get_mut()
            .ignoring_poison()
            .push((method, url.to_string(), response));
        self
    }

    pub fn asked(&self) -> Vec<Request> {
        self.asked.lock_ignoring_poison().clone()
    }
}

impl Transport for Recorded {
    fn send(&self, request: &Request) -> Result<Response> {
        self.asked.lock_ignoring_poison().push(request.clone());
        let mut answers = self.answers.lock_ignoring_poison();
        let fits = |(m, url, _): &(Method, String, Response)| *m == request.method && *url == request.url;
        let first = answers
            .iter()
            .position(fits)
            .ok_or_else(|| Error::Network(format!("no recording for {}", request.url)))?;
        let more = answers.iter().skip(first + 1).any(fits);
        Ok(if more {
            answers.remove(first).2
        } else {
            answers[first].2.clone()
        })
    }
}

/// `response` as `Ok`, or the error its status means; `what` names the thing asked for.
pub(crate) fn checked(response: Response, host: &str, what: &str) -> Result<Response> {
    let status = response.status;
    if (200..300).contains(&status) {
        return Ok(response);
    }
    let remaining = response
        .header("x-ratelimit-remaining")
        .or(response.header("ratelimit-remaining"));
    let after = response
        .header("retry-after")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map(|seconds| now() + seconds);
    // GitHub's secondary limits answer 403 with `retry-after` while the hourly quota has requests left.
    let limited = status == 429 || (status == 403 && (remaining == Some("0") || after.is_some()));
    if limited {
        let reset = response
            .header("x-ratelimit-reset")
            .or(response.header("ratelimit-reset"))
            .and_then(|v| v.trim().parse().ok());
        return Err(Error::RateLimited { until: after.or(reset) });
    }
    if status == 403
        && let Some(scope) = missing_scope(&response)
    {
        return Err(Error::MissingScope {
            host: host.to_string(),
            scope,
        });
    }
    let message = message(&response);
    Err(match status {
        401 => Error::Unauthorized { host: host.to_string() },
        403 => Error::Forbidden { message },
        404 => Error::NotFound { what: what.to_string() },
        _ => Error::Http { status, message },
    })
}

/// What a refusal names as missing from the token: GitHub's `x-accepted-github-permissions` for fine-grained tokens,
/// GitLab's `insufficient_scope` with its `scope`, the `required=[…]` of Forgejo's and Gitea's message, and
/// nothing named for GitHub's "Resource not accessible by …", which classic tokens and apps get.
fn missing_scope(response: &Response) -> Option<String> {
    if let Some(wanted) = response.header("x-accepted-github-permissions") {
        return Some(wanted.trim().to_string());
    }
    let body: serde_json::Value = serde_json::from_slice(&response.body).ok()?;
    if body.get("error").and_then(serde_json::Value::as_str) == Some("insufficient_scope") {
        let scope = body.get("scope").and_then(serde_json::Value::as_str).unwrap_or("api");
        return Some(scope.to_string());
    }
    let message = body.get("message").and_then(serde_json::Value::as_str)?;
    if let Some((_, wanted)) = message.split_once("does not have at least one of required scope(s)") {
        let scopes = wanted.split_once('[').and_then(|(_, rest)| rest.split_once(']'));
        return Some(scopes.map_or_else(String::new, |(scopes, _)| scopes.trim().replace(' ', ", ")));
    }
    message.starts_with("Resource not accessible by").then(String::new)
}

/// The `message` both services put in their error bodies, else the start of the body.
fn message(response: &Response) -> String {
    let text = response.text();
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| {
            v.get("message")
                .or(v.get("error"))
                .map(|m| m.as_str().map_or_else(|| m.to_string(), str::to_string))
        })
        .unwrap_or_else(|| text.chars().take(200).collect())
}

pub(crate) fn json<T: DeserializeOwned>(response: &Response) -> Result<T> {
    serde_json::from_slice(&response.body).map_err(|e| Error::Decode(e.to_string()))
}

/// The URL of the next page from a `Link` header, which both services send.
pub(crate) fn next_page(response: &Response) -> Option<String> {
    let link = response.header("link")?;
    link.split(',').find_map(|part| {
        let (url, params) = part.split_once(';')?;
        params
            .split(';')
            .any(|p| p.trim().replace(' ', "") == "rel=\"next\"")
            .then(|| url.trim().trim_start_matches('<').trim_end_matches('>').to_string())
    })
}

/// The next page by GitLab's `x-next-page` header, for a list that sends no `Link`.
pub(crate) fn next_numbered_page(url: &str, response: &Response) -> Option<String> {
    let page: u32 = response.header("x-next-page")?.trim().parse().ok()?;
    let mut parts: Vec<String> = Vec::new();
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    for part in query.split('&').filter(|p| !p.is_empty() && !p.starts_with("page=")) {
        parts.push(part.to_string());
    }
    parts.push(format!("page={page}"));
    Some(format!("{base}?{}", parts.join("&")))
}

/// Seconds since 1970.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(status: u16, headers: &[(&str, &str)], body: &str) -> Response {
        Response {
            status,
            headers: headers
                .iter()
                .map(|(n, v)| ((*n).to_string(), (*v).to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn statuses_become_typed_errors_and_spent_limits_say_until_when() {
        assert!(checked(response(200, &[], "{}"), "h", "x").is_ok());
        assert_eq!(
            checked(
                response(401, &[], "{\"message\":\"Bad credentials\"}"),
                "github.com",
                "x"
            ),
            Err(Error::Unauthorized {
                host: "github.com".into()
            })
        );
        assert_eq!(
            checked(
                response(
                    403,
                    &[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "1800000000")],
                    ""
                ),
                "h",
                "x"
            ),
            Err(Error::RateLimited {
                until: Some(1_800_000_000)
            })
        );
        assert_eq!(
            checked(
                response(
                    403,
                    &[("x-ratelimit-remaining", "12")],
                    "{\"message\":\"Resource not accessible\"}"
                ),
                "h",
                "x"
            ),
            Err(Error::Forbidden {
                message: "Resource not accessible".into()
            })
        );
        assert_eq!(
            checked(
                response(
                    403,
                    &[],
                    r#"{"error":"insufficient_scope","error_description":"higher privileges","scope":"api"}"#
                ),
                "gitlab.com",
                "x"
            ),
            Err(Error::MissingScope {
                host: "gitlab.com".into(),
                scope: "api".into()
            })
        );
        assert_eq!(
            checked(
                response(403, &[("x-accepted-github-permissions", "pull_requests=write")], "{}"),
                "github.com",
                "x"
            ),
            Err(Error::MissingScope {
                host: "github.com".into(),
                scope: "pull_requests=write".into()
            })
        );
        assert_eq!(
            checked(
                response(
                    403,
                    &[],
                    r#"{"message":"Resource not accessible by personal access token"}"#
                ),
                "github.com",
                "x"
            ),
            Err(Error::MissingScope {
                host: "github.com".into(),
                scope: String::new()
            })
        );
        assert!(matches!(
            checked(response(429, &[("retry-after", "30")], ""), "h", "x"),
            Err(Error::RateLimited { until: Some(_) })
        ));
        assert_eq!(
            checked(
                response(404, &[], "{\"message\":\"404 Project Not Found\"}"),
                "h",
                "project"
            ),
            Err(Error::NotFound { what: "project".into() })
        );
        assert_eq!(
            checked(response(500, &[], "boom"), "h", "x"),
            Err(Error::Http {
                status: 500,
                message: "boom".into()
            })
        );
    }

    #[test]
    fn a_request_or_answer_shown_for_debugging_keeps_its_secrets() {
        let request = Request {
            method: Method::Post,
            url: "https://gitlab.com/oauth/token".into(),
            headers: vec![
                ("Authorization".into(), "Bearer glpat-secret".into()),
                ("Accept".into(), "application/json".into()),
            ],
            body: b"refresh_token=also-secret".to_vec(),
        };
        let shown = format!("{request:?}");
        assert!(
            !shown.contains("glpat-secret") && !shown.contains("also-secret"),
            "{shown}"
        );
        assert!(shown.contains("application/json") && shown.contains("https://gitlab.com/oauth/token"));
        let answer = response(200, &[], r#"{"access_token":"gho_secret"}"#);
        assert!(!format!("{answer:?}").contains("gho_secret"));
    }

    #[test]
    fn the_next_page_comes_from_the_link_header() {
        let page = response(
            200,
            &[(
                "link",
                "<https://api.github.com/x?page=1>; rel=\"prev\", <https://api.github.com/x?page=3>; rel=\"next\"",
            )],
            "",
        );
        assert_eq!(next_page(&page).as_deref(), Some("https://api.github.com/x?page=3"));
        assert_eq!(next_page(&response(200, &[], "")), None);
    }

    #[test]
    fn a_wait_the_service_asks_for_is_a_rate_limit_and_goes_before_the_quotas_reset() {
        let headers = [
            ("retry-after", "30"),
            ("x-ratelimit-remaining", "4000"),
            ("x-ratelimit-reset", "99999999999"),
        ];
        for status in [403, 429] {
            let limited = checked(response(status, &headers, ""), "h", "x");
            assert!(
                matches!(limited, Err(Error::RateLimited { until: Some(until) }) if until < 99_999_999_999),
                "{status}: {limited:?}"
            );
        }
    }
}

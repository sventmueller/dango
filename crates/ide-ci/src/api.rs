//! The API of one repository on whatever service: requests with the token of its host, and lists read page by page.

use std::sync::Arc;

use crate::error::{Error, Result};
use crate::forge::{Forge, Kind};
use crate::http::{self, MAX_PAGES, Method, Request, Response, Transport};

/// The API of one repository, with the token of its host if there is one.
#[derive(Clone)]
pub struct Client {
    pub(crate) forge: Forge,
    token: Option<String>,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("forge", &self.forge)
            .field("token", &self.token.as_ref().map(|_| "…"))
            .finish_non_exhaustive()
    }
}

impl Client {
    /// A client for `forge` that sends `token`, which must belong to the forge's host.
    pub fn new(forge: Forge, token: Option<String>, transport: Arc<dyn Transport>) -> Client {
        Client {
            forge,
            token,
            transport,
        }
    }

    pub fn forge(&self) -> &Forge {
        &self.forge
    }

    /// The token it sends, for a process that talks to the forge in its place.
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub(crate) fn get(&self, url: &str, what: &str) -> Result<Response> {
        self.call(Method::Get, url, what, None)
    }

    pub(crate) fn post(&self, url: &str, what: &str) -> Result<Response> {
        match self.call(Method::Post, url, what, None) {
            // Forgejo cancels runs from version 16 on and re-runs them from version 17 on.
            Err(Error::NotFound { .. }) if self.forge.kind == Kind::Forgejo => Err(Error::Http {
                status: 404,
                message: "this version of Forgejo cannot do that through its API".into(),
            }),
            answer => answer,
        }
    }

    pub(crate) fn post_json(&self, url: &str, what: &str, body: &serde_json::Value) -> Result<Response> {
        self.call(Method::Post, url, what, Some(body))
    }

    fn call(&self, method: Method, url: &str, what: &str, body: Option<&serde_json::Value>) -> Result<Response> {
        let mut headers = match self.forge.kind {
            Kind::GitHub => vec![
                ("Accept".to_string(), "application/vnd.github+json".to_string()),
                ("X-GitHub-Api-Version".to_string(), "2022-11-28".to_string()),
            ],
            Kind::GitLab | Kind::Forgejo | Kind::Gitea => vec![("Accept".to_string(), "application/json".to_string())],
        };
        if let Some(token) = &self.token {
            if !crate::forge::may_carry_secrets(url) {
                return Err(Error::Network(format!(
                    "{url} is not an HTTPS address, so it gets no token"
                )));
            }
            headers.push(("Authorization".to_string(), format!("Bearer {token}")));
        }
        if body.is_some() {
            headers.push(("Content-Type".to_string(), "application/json".to_string()));
        }
        let request = Request {
            method,
            url: url.to_string(),
            headers,
            body: body.map(|b| b.to_string().into_bytes()).unwrap_or_default(),
        };
        http::checked(self.transport.send(&request)?, &self.forge.host, what)
    }

    /// Every page of a list from `url` on, up to `MAX_PAGES`, each read by `read`. A `Link` to a page off the API's
    /// scheme, host and port is not followed, since the token goes along; GitLab's page number takes its place.
    pub(crate) fn pages<T>(&self, url: &str, what: &str, read: impl Fn(&Response) -> Result<Vec<T>>) -> Result<Vec<T>> {
        self.pages_until(usize::MAX, url, what, read)
    }

    /// The pages of [`Client::pages`] until there are `enough` items, which are at most as many.
    pub(crate) fn pages_until<T>(
        &self,
        enough: usize,
        url: &str,
        what: &str,
        read: impl Fn(&Response) -> Result<Vec<T>>,
    ) -> Result<Vec<T>> {
        self.collect_pages(enough, url, what, read, false)
    }

    /// A partial list cannot establish which issue was released first.
    pub(crate) fn complete_pages<T>(
        &self,
        url: &str,
        what: &str,
        read: impl Fn(&Response) -> Result<Vec<T>>,
    ) -> Result<Vec<T>> {
        self.collect_pages(usize::MAX, url, what, read, true)
    }

    fn collect_pages<T>(
        &self,
        enough: usize,
        url: &str,
        what: &str,
        read: impl Fn(&Response) -> Result<Vec<T>>,
        complete: bool,
    ) -> Result<Vec<T>> {
        let mut items = Vec::new();
        let mut next = Some(url.to_string());
        for _ in 0..MAX_PAGES {
            let Some(url) = next.take() else { break };
            let response = self.get(&url, what)?;
            items.extend(read(&response)?);
            if items.len() >= enough {
                items.truncate(enough);
                break;
            }
            let link = http::next_page(&response);
            next = link
                .as_ref()
                .filter(|page| same_origin(page, &self.forge.api))
                .cloned()
                .or_else(|| http::next_numbered_page(&url, &response));
            if complete && link.is_some() && next.is_none() {
                return Err(Error::Decode(format!("unreachable next page of {what}")));
            }
        }
        if complete && next.is_some() {
            return Err(Error::Decode(format!(
                "incomplete list of {what} after {MAX_PAGES} pages"
            )));
        }
        Ok(items)
    }
}

/// Whether `a` and `b` have the same scheme, host and port, as written.
fn same_origin(a: &str, b: &str) -> bool {
    let origin = |url: &str| {
        let (scheme, rest) = url.split_once("://")?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        Some((scheme.to_ascii_lowercase(), rest[..end].to_ascii_lowercase()))
    };
    origin(a).is_some_and(|origin_a| origin(b) == Some(origin_a))
}

/// `text` with every character but the unreserved ones percent-encoded, for a path segment or query value.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Run;

    fn run(id: u64) -> Run {
        Run {
            id,
            name: "CI".into(),
            state: crate::model::State::Failed,
            url: String::new(),
            branch: None,
            sha: "abc".into(),
            event: None,
            number: 1,
            created: None,
            updated: None,
        }
    }

    fn asked(recorded: &crate::http::Recorded) -> Vec<String> {
        recorded.asked().into_iter().map(|request| request.url).collect()
    }

    #[test]
    fn a_next_page_off_the_apis_origin_is_not_asked_with_the_token() {
        assert!(same_origin("https://API.github.com/x?page=2", "https://api.github.com"));
        assert!(!same_origin("http://api.github.com/x", "https://api.github.com"));
        assert!(!same_origin(
            "https://api.github.com.example/x",
            "https://api.github.com"
        ));
        assert!(!same_origin(
            "https://gitlab.example.com:8443/x",
            "https://gitlab.example.com/api/v4"
        ));
        let github = crate::forge::candidates("git@github.com:acme/widget.git", &[]).remove(0);
        let first = "https://api.github.com/repos/acme/widget/actions/runs/7/jobs?filter=latest&per_page=100";
        let recorded = Arc::new(crate::http::Recorded::new().answer(
            Method::Get,
            first,
            200,
            r#"{"jobs": []}"#,
            &[("link", "<https://elsewhere.example/jobs?page=2>; rel=\"next\"")],
        ));
        let client = Client::new(github, Some("secret".into()), recorded.clone());
        assert!(client.jobs(&run(7)).unwrap().is_empty());
        assert_eq!(asked(&recorded), [first]);

        let gitlab = crate::forge::candidates("git@gitlab.com:group/app.git", &[]).remove(0);
        let first = "https://gitlab.com/api/v4/projects/group%2Fapp/pipelines/7/jobs?include_retried=true&per_page=100";
        let second =
            "https://gitlab.com/api/v4/projects/group%2Fapp/pipelines/7/jobs?include_retried=true&per_page=100&page=2";
        let plain = "<http://gitlab.com/api/v4/projects/group%2Fapp/pipelines/7/jobs?page=2>; rel=\"next\"";
        let recorded = Arc::new(
            crate::http::Recorded::new()
                .answer(Method::Get, first, 200, "[]", &[("link", plain), ("x-next-page", "2")])
                .answer(Method::Get, second, 200, "[]", &[]),
        );
        let client = Client::new(gitlab, Some("secret".into()), recorded.clone());
        assert!(client.jobs(&run(7)).unwrap().is_empty());
        assert_eq!(
            asked(&recorded),
            [first, second],
            "the page number keeps the request on HTTPS"
        );
    }

    #[test]
    fn a_token_never_goes_to_a_plain_address_off_this_mac() {
        let mut forge = crate::forge::candidates("git@gitlab.com:group/app.git", &[]).remove(0);
        forge.api = "http://gitlab.com/api/v4".into();
        let recorded = Arc::new(crate::http::Recorded::new().answer(
            Method::Get,
            "http://gitlab.com/api/v4/user",
            200,
            r#"{"username": "someone"}"#,
            &[],
        ));
        let client = Client::new(forge.clone(), Some("secret".into()), recorded.clone());
        assert!(matches!(client.account(), Err(Error::Network(_))));
        assert!(recorded.asked().is_empty());
        let anonymous = Client::new(forge, None, recorded.clone());
        assert_eq!(anonymous.account().unwrap(), "someone");
        assert!(
            recorded.asked()[0]
                .headers
                .iter()
                .all(|(name, _)| name != "Authorization")
        );
    }

    #[test]
    fn paths_and_branch_names_are_encoded_whole() {
        assert_eq!(encode("group/sub/app"), "group%2Fsub%2Fapp");
        assert_eq!(encode("feature/ä b"), "feature%2F%C3%A4%20b");
        assert_eq!(encode("main"), "main");
    }
}

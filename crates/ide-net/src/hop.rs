//! One request and its own answer, for a caller that has to know every host before anything is sent there: a redirect
//! comes back as an answer instead of being followed.

use std::io::Read;

use ureq::http::Uri;

pub struct Request<'a> {
    /// Such as `GET`.
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

pub struct Reply {
    pub status: u16,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    /// The size, if the server said.
    pub length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(own, _)| own == name)
            .map(|(_, value)| value.as_str())
    }

    /// Where a redirect of `url` leads; none if it is none.
    pub fn redirect(&self, url: &str) -> Option<String> {
        matches!(self.status, 301 | 302 | 303 | 307 | 308)
            .then(|| self.header("location"))
            .flatten()
            .map(|to| joined(url, to))
    }
}

/// The host an HTTPS address leads to, in lower case, with its port when that is not the usual one; none for another
/// scheme and for an address that names a user, which only hides the host from a reader.
pub fn host_of(url: &str) -> Option<String> {
    let uri: Uri = url.parse().ok()?;
    let authority = uri.authority()?;
    if uri.scheme_str() != Some("https") || authority.as_str().contains('@') {
        return None;
    }
    let host = authority.host().trim_end_matches('.').to_ascii_lowercase();
    match authority.port_u16() {
        _ if host.is_empty() => None,
        None | Some(443) => Some(host),
        Some(port) => Some(format!("{host}:{port}")),
    }
}

/// The address `to` names when it stands in an answer of `url`.
fn joined(url: &str, to: &str) -> String {
    if to.contains("://") {
        return to.to_string();
    }
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    if let Some(other) = to.strip_prefix("//") {
        return format!("{scheme}://{other}");
    }
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if to.starts_with('/') {
        return format!("{scheme}://{host}{to}");
    }
    let folder = path
        .rsplit_once('/')
        .map_or(String::new(), |(folder, _)| format!("{folder}/"));
    format!("{scheme}://{host}/{folder}{to}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_the_one_the_request_goes_to() {
        assert_eq!(host_of("https://GitHub.com./a?b#c").as_deref(), Some("github.com"));
        assert_eq!(host_of("https://a.example:443/x").as_deref(), Some("a.example"));
        assert_eq!(host_of("https://a.example:8443").as_deref(), Some("a.example:8443"));
        assert_eq!(host_of("https://a.example/@b.example").as_deref(), Some("a.example"));
        for bad in [
            "http://a.example",
            "https://github.com@evil.example/",
            "file:///etc/passwd",
            "https://",
            "a",
            "https://a b/",
        ] {
            assert_eq!(host_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_redirect_leads_where_its_address_says_seen_from_the_first() {
        let from = "https://a.example/one/two?x#y";
        for (to, end) in [
            ("https://b.example/z", "https://b.example/z"),
            ("//b.example/z", "https://b.example/z"),
            ("/z", "https://a.example/z"),
            ("z", "https://a.example/one/z"),
        ] {
            let reply = Reply {
                status: 302,
                headers: vec![("location".into(), to.into())],
                length: None,
                body: Box::new(std::io::empty()),
            };
            assert_eq!(reply.redirect(from).as_deref(), Some(end));
        }
        assert_eq!(joined("https://a.example", "z"), "https://a.example/z");
    }
}

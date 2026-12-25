//! The network as one extension sees it: over HTTPS only, and each host, also one a redirect leads to, needs the
//! user's right (E551).

use std::io::{self, Read};

use ide_core::Cancel;
use ide_extension_wire::{HttpMethod, Redirects};
use ide_extensions::ExtensionId;
use ide_net::{Download, Net, Reply, Request, host_of};

use crate::error::Reason;
use crate::rights::{Right, Rights};

/// The most redirects of one request, whatever the extension allows.
const REDIRECTS: u32 = 10;

/// The largest answer an extension gets in its memory.
const ANSWER: u64 = 24 * 1024 * 1024;

pub(crate) struct Fetch<'a> {
    pub(crate) net: &'a dyn Net,
    pub(crate) rights: &'a Rights,
    pub(crate) extension: &'a ExtensionId,
    pub(crate) cancel: &'a Cancel,
    /// A host another right covers already, as the registry for a package.
    pub(crate) covered: Option<&'a str>,
}

pub(crate) struct Wanted<'a> {
    pub(crate) method: HttpMethod,
    pub(crate) url: &'a str,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    pub(crate) redirects: Redirects,
}

/// The headers and body of an answer.
pub(crate) type Whole = (Vec<(String, String)>, Vec<u8>);

impl Fetch<'_> {
    /// The answer to `wanted` after its redirects, whatever its status.
    pub(crate) fn follow(&self, wanted: Wanted) -> Result<Reply, Reason> {
        let Wanted {
            mut method,
            url,
            mut headers,
            mut body,
            redirects,
        } = wanted;
        let mut url = url.to_string();
        headers.retain(|(name, _)| !is_ours(name));
        let mut left = match redirects {
            Redirects::None => 0,
            Redirects::UpTo(most) => most.min(REDIRECTS),
            Redirects::All => REDIRECTS,
        };
        loop {
            let host = self.may_reach(&url)?;
            let request = Request {
                method: name(method),
                url: &url,
                headers: &headers,
                body: &body,
            };
            let reply = self.net.once(&request)?;
            let Some(next) = reply.redirect(&url) else {
                return Ok(reply);
            };
            if redirects == Redirects::None {
                return Ok(reply);
            }
            left = left.checked_sub(1).ok_or("the address redirects too often")?;
            if host_of(&next).as_deref() != Some(host.as_str()) {
                headers.retain(|(name, _)| !is_credential(name));
            }
            if reply.status == 303 || (matches!(reply.status, 301 | 302) && method == HttpMethod::Post) {
                method = if method == HttpMethod::Head {
                    method
                } else {
                    HttpMethod::Get
                };
                body = Vec::new();
                headers.retain(|(name, _)| !name.to_ascii_lowercase().starts_with("content-"));
            }
            url = next;
        }
    }

    /// The host of `url` once the extension may load from it.
    fn may_reach(&self, url: &str) -> Result<String, Reason> {
        let host = host_of(url).ok_or_else(|| Reason(format!("{url} is not an HTTPS address")))?;
        if self.cancel.is_cancelled() {
            return Err("the extension was stopped".into());
        }
        if self.covered != Some(host.as_str()) {
            self.rights
                .need(self.extension, Right::Host(host.clone()), self.cancel)
                .map_err(Reason::of)?;
        }
        Ok(host)
    }

    /// The headers and body of a successful answer.
    pub(crate) fn whole(&self, wanted: Wanted) -> Result<Whole, Reason> {
        let url = wanted.url.to_string();
        let reply = succeeded(self.follow(wanted)?, &url)?;
        let mut body = Vec::new();
        reply.body.take(ANSWER + 1).read_to_end(&mut body)?;
        if body.len() as u64 > ANSWER {
            return Err(Reason(format!("{url} is larger than {ANSWER} bytes")));
        }
        Ok((reply.headers, body))
    }

    /// The JSON at `url`.
    pub(crate) fn json(&self, url: &str) -> Result<serde_json::Value, Reason> {
        let wanted = Wanted {
            method: HttpMethod::Get,
            url,
            headers: vec![("accept".into(), "application/json".into())],
            body: Vec::new(),
            redirects: Redirects::All,
        };
        serde_json::from_slice(&self.whole(wanted)?.1).map_err(Reason::of)
    }
}

/// Downloads of the app's own code for the extension go the same way.
impl Net for Fetch<'_> {
    fn get(&self, url: &str, accept: &str) -> io::Result<Download> {
        let wanted = Wanted {
            method: HttpMethod::Get,
            url,
            headers: vec![("accept".into(), accept.into())],
            body: Vec::new(),
            redirects: Redirects::All,
        };
        let reply = self
            .follow(wanted)
            .and_then(|reply| succeeded(reply, url))
            .map_err(io::Error::other)?;
        Ok(Download {
            length: reply.length,
            body: reply.body,
        })
    }
}

fn succeeded(reply: Reply, url: &str) -> Result<Reply, Reason> {
    match reply.status {
        200..=399 => Ok(reply),
        status => Err(Reason(format!("{url} answered with status {status}"))),
    }
}

/// Headers the connection sets: one that names another host would reach it under the right for this one.
fn is_ours(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "host"
            | "connection"
            | "content-length"
            | "transfer-encoding"
            | "upgrade"
            | "te"
            | "trailer"
            | "accept-encoding"
    ) || name.starts_with("proxy-")
}

/// Headers another host must not see.
fn is_credential(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["authorization", "cookie"].contains(&name.as_str())
        || ["token", "key", "secret"].iter().any(|part| name.contains(part))
}

fn name(method: HttpMethod) -> &'static str {
    match method {
        HttpMethod::Get => "GET",
        HttpMethod::Head => "HEAD",
        HttpMethod::Post => "POST",
        HttpMethod::Put => "PUT",
        HttpMethod::Delete => "DELETE",
        HttpMethod::Options => "OPTIONS",
        HttpMethod::Patch => "PATCH",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rights::Decision;
    use std::sync::Mutex;

    /// A network of pages: an address, its status, and where it leads or what it holds.
    struct Pages(&'static [(&'static str, u16, &'static str)], Mutex<Vec<String>>);

    impl Net for Pages {
        fn get(&self, _: &str, _: &str) -> io::Result<Download> {
            Err(io::Error::other("only single requests"))
        }

        fn once(&self, request: &Request) -> io::Result<Reply> {
            let names: Vec<&str> = request.headers.iter().map(|(name, _)| name.as_str()).collect();
            let seen = format!("{} {} {}", request.method, request.url, names.join(","));
            self.1.lock().unwrap().push(seen);
            let page = self.0.iter().find(|(url, ..)| *url == request.url);
            let (_, status, text) = page.ok_or_else(|| io::Error::other("no such page"))?;
            let headers = vec![("location".to_string(), (*text).to_string())];
            Ok(Reply {
                status: *status,
                headers,
                length: None,
                body: Box::new(text.as_bytes()),
            })
        }
    }

    const PAGES: &[(&str, u16, &str)] = &[
        ("https://a.example/start", 302, "https://b.example/file"),
        ("https://b.example/file", 200, "done"),
        ("https://a.example/plain", 302, "http://a.example/file"),
        ("https://a.example/round", 302, "/round"),
        ("https://a.example/missing", 404, "no"),
    ];

    /// What loading `url` gives with the right for the hosts `allowed`, all others refused, and the requests made.
    fn load(url: &str, allowed: &[&str], redirects: Redirects) -> (Result<Vec<u8>, String>, Vec<String>) {
        let dir = ide_core::testing::scratch("fetch");
        let rights = Rights::open(dir.join("rights.json"), Box::new(|_| {})).unwrap();
        let extension = ExtensionId::new("birch").unwrap();
        let answers = ["a.example", "b.example"].map(|host| {
            let decision = if allowed.contains(&host) {
                Decision::Allowed
            } else {
                Decision::Refused
            };
            (Right::Host(host.into()), decision)
        });
        rights.decide(&extension, &answers).unwrap();
        let net = Pages(PAGES, Mutex::default());
        let fetch = Fetch {
            net: &net,
            rights: &rights,
            extension: &extension,
            cancel: &Cancel::new(),
            covered: None,
        };
        let header = |name: &str| (name.to_string(), "x".to_string());
        let wanted = Wanted {
            method: HttpMethod::Get,
            url,
            headers: vec![header("Host"), header("Authorization"), header("Accept")],
            body: Vec::new(),
            redirects,
        };
        let loaded = fetch.whole(wanted).map(|(_, body)| body).map_err(|why| why.0);
        let seen = std::mem::take(&mut *net.1.lock().unwrap());
        (loaded, seen)
    }

    #[test]
    fn a_redirect_to_another_host_needs_its_own_right_and_loses_the_credentials() {
        let start = "https://a.example/start";
        let (refused, seen) = load(start, &["a.example"], Redirects::All);
        assert!(refused.unwrap_err().contains("b.example"));
        assert_eq!(
            seen,
            ["GET https://a.example/start Authorization,Accept"],
            "nothing reached the other host"
        );
        let (loaded, seen) = load(start, &["a.example", "b.example"], Redirects::All);
        assert_eq!(loaded.unwrap(), b"done");
        assert_eq!(seen[1], "GET https://b.example/file Accept");
        assert!(load(start, &[], Redirects::All).1.is_empty());
    }

    #[test]
    fn plain_http_endless_redirects_and_failures_are_refused() {
        let both = &["a.example", "b.example"];
        assert!(load("https://a.example/plain", both, Redirects::All).0.is_err());
        let (round, seen) = load("https://a.example/round", both, Redirects::All);
        assert!(round.is_err() && seen.len() == 11, "{}", seen.len());
        assert_eq!(load("https://a.example/round", both, Redirects::UpTo(2)).1.len(), 3);
        assert!(load("https://a.example/start", both, Redirects::None).0.is_ok());
        assert!(load("https://a.example/missing", both, Redirects::All).0.is_err());
    }
}

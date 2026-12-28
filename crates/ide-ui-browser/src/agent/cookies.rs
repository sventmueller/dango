//! The cookies of the site an agent's tab shows, those hidden from its scripts included.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2_foundation::{NSArray, NSDictionary, NSHTTPCookie, NSURL};
use objc2_web_kit::WKHTTPCookieStore;

use super::Fault;
use super::calls::Reply;
use super::page::cut;
use super::view::AgentView;
use ide_ui_common::util::{guarded, ns};

/// The most of one cookie's value a list shows, in characters.
const SHOWN: usize = 4000;

/// What to do with the entries of a storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Storage {
    /// `cookies`, `local` or `session`.
    pub kind: String,
    /// `list`, `set`, `delete` or `clear`.
    pub action: String,
    pub name: String,
    pub value: String,
}

/// Whether pages of `host` get a cookie of `domain`.
fn belongs(host: &str, domain: &str) -> bool {
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    !domain.is_empty() && (host == domain || host.strip_suffix(&domain).is_some_and(|rest| rest.ends_with('.')))
}

/// The header that sets the cookie, where its name and value can stand in one.
fn header(name: &str, value: &str) -> Option<String> {
    let odd = |c: char| c.is_control() || matches!(c, ';' | ',');
    let is_plain = !name.is_empty() && !name.contains(|c: char| odd(c) || c == '=' || c.is_whitespace());
    (is_plain && !value.contains(odd)).then(|| format!("{name}={value}; Path=/"))
}

fn line(cookie: &NSHTTPCookie) -> String {
    let mut marks = vec![format!("domain {}", cookie.domain()), format!("path {}", cookie.path())];
    if cookie.isHTTPOnly() {
        marks.push("HttpOnly".into());
    }
    if cookie.isSecure() {
        marks.push("Secure".into());
    }
    if cookie.expiresDate().is_none() {
        marks.push("session".into());
    }
    format!(
        "{} = {} ({})",
        cookie.name(),
        cut(&cookie.value().to_string(), SHOWN),
        marks.join(", ")
    )
}

impl AgentView {
    fn cookie_store(&self) -> Retained<WKHTTPCookieStore> {
        // SAFETY: The store of the view's own configuration, on the main thread.
        unsafe { self.web().configuration().websiteDataStore().httpCookieStore() }
    }

    /// Does what `asked` says with the cookies of the page at `url`, for the call `number`.
    pub(super) fn cookies(&self, number: u64, url: &str, asked: Storage) {
        let Some(url) = NSURL::URLWithString(&ns(url)) else {
            return self.answer(number, Err(Fault::NoPage));
        };
        if asked.action == "set" {
            return self.set_cookie(number, &url, &asked);
        }
        let host = url.host().map(|host| host.to_string()).unwrap_or_default();
        let view = Weak::from(self);
        let handler = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            guarded((), || {
                let Some(view) = view.load() else { return };
                // SAFETY: WebKit hands over a list that is valid for the duration of the call.
                let cookies = unsafe { cookies.as_ref() };
                let mine = |cookie: &Retained<NSHTTPCookie>| {
                    belongs(&host, &cookie.domain().to_string())
                        && (asked.name.is_empty() || cookie.name().to_string() == asked.name)
                };
                let found: Vec<_> = cookies.iter().filter(mine).collect();
                view.answer(number, view.with_cookies(&asked, &found));
            });
        });
        // SAFETY: WebKit copies the block, which it calls once on the main thread.
        unsafe { self.cookie_store().getAllCookies(&handler) };
    }

    fn with_cookies(&self, asked: &Storage, found: &[Retained<NSHTTPCookie>]) -> Result<Reply, Fault> {
        if asked.action == "list" {
            let lines: Vec<_> = found.iter().map(|cookie| line(cookie)).collect();
            let text = if lines.is_empty() {
                "(empty)".to_string()
            } else {
                lines.join("\n")
            };
            return Ok(Reply::Text(text));
        }
        if found.is_empty() && asked.action == "delete" {
            return Err(Fault::Page("there is no cookie of this name".to_string()));
        }
        for cookie in found {
            // SAFETY: The store and the cookie live on the main thread, and nothing waits for the end.
            unsafe { self.cookie_store().deleteCookie_completionHandler(cookie, None) };
        }
        Ok(Reply::Text(format!("Deleted {}.", found.len())))
    }

    fn set_cookie(&self, number: u64, url: &NSURL, asked: &Storage) {
        let header = header(&asked.name, &asked.value).map(|header| {
            let fields = NSDictionary::from_retained_objects(&[&*ns("Set-Cookie")], &[ns(&header)]);
            NSHTTPCookie::cookiesWithResponseHeaderFields_forURL(&fields, url)
        });
        let Some(cookie) = header.and_then(|cookies| cookies.firstObject()) else {
            let why = "a cookie needs a name without spaces, `=` and `;` and a value without `;` and `,`";
            return self.answer(number, Err(Fault::Page(why.to_string())));
        };
        let view = Weak::from(self);
        let handler = RcBlock::new(move || {
            guarded((), || {
                if let Some(view) = view.load() {
                    view.answer(number, Ok(Reply::Text("Set.".to_string())));
                }
            });
        });
        // SAFETY: The store and the cookie live on the main thread; WebKit calls the block there once it is set.
        unsafe { self.cookie_store().setCookie_completionHandler(&cookie, Some(&handler)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cookies_the_page_gets_are_its_own() {
        assert!(belongs("app.example.org", ".example.org") && belongs("LOCALHOST", "localhost"));
        assert!(!belongs("badexample.org", "example.org") && !belongs("example.org", "app.example.org"));
        assert!(!belongs("example.org", "."));
    }

    #[test]
    fn a_cookie_cannot_bring_attributes_of_its_own() {
        assert_eq!(header("a", "b=c").as_deref(), Some("a=b=c; Path=/"));
        for (name, value) in [
            ("", "b"),
            ("a b", "c"),
            ("a=b", "c"),
            ("a", "b; Domain=x"),
            ("a", "b\nc"),
            ("a", "b,c=d"),
        ] {
            assert_eq!(header(name, value), None, "{name}={value}");
        }
    }
}

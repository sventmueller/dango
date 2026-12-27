//! Which site an address belongs to, as the user is asked about it.

use ide_browser::address;

/// What a page of an agent's tab may be asked to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    /// The empty page, which belongs to no site.
    Blank,
    /// A page of the site with this origin.
    Site(String),
    /// Anything else, such as a file, `data:` or another app's scheme.
    Refused,
}

pub(super) fn place(url: &str) -> Place {
    let page = url.split(['?', '#']).next().unwrap_or(url);
    if page.eq_ignore_ascii_case("about:blank") {
        return Place::Blank;
    }
    let web = matches!(address::scheme_of(url).as_deref(), Some("http" | "https"));
    // URL parsers disagree on whether a backslash ends the host, so an address with one before its path has no sure site.
    let host = url.split(['?', '#']).next().unwrap_or(url).split('/').nth(2);
    if !web || host.is_none_or(|host| host.contains('\\')) {
        return Place::Refused;
    }
    address::origin(url).map_or(Place::Refused, Place::Site)
}

/// The address an agent gave, if the browser may ask to open it.
pub(super) fn address(given: &str) -> Option<&str> {
    let given = given.trim();
    (place(given) != Place::Refused).then_some(given)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(url: &str) -> Option<String> {
        match place(url) {
            Place::Site(origin) => Some(origin),
            _ => None,
        }
    }

    #[test]
    fn a_site_is_scheme_host_and_a_port_that_is_not_the_default() {
        assert_eq!(
            site("HTTPS://Example.ORG:443/a?b#c").as_deref(),
            Some("https://example.org")
        );
        assert_eq!(site("http://localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(site("http://localhost:80/").as_deref(), Some("http://localhost"));
        assert_eq!(
            site("https://example.org:80/").as_deref(),
            Some("https://example.org:80")
        );
        assert_eq!(site("http://[::1]:8080/x").as_deref(), Some("http://[::1]:8080"));
        assert_eq!(site("http://[2001:DB8::1]/").as_deref(), Some("http://[2001:db8::1]"));
    }

    #[test]
    fn a_name_before_the_host_does_not_pass_for_it() {
        assert_eq!(
            site("http://localhost:3000@evil.example/").as_deref(),
            Some("http://evil.example")
        );
        assert_eq!(
            site("http://evil.example/@localhost").as_deref(),
            Some("http://evil.example")
        );
        assert_eq!(place("http://evil.example\\@localhost/"), Place::Refused);
    }

    #[test]
    fn only_web_pages_and_the_empty_page_open() {
        assert_eq!(place("about:blank"), Place::Blank);
        assert_eq!(place("about:blank#top"), Place::Blank);
        for url in [
            "file:///etc/hosts",
            "data:text/html,<p>",
            "javascript:alert(1)",
            "blob:https://example.org/1",
            "about:config",
            "x-apple.systempreferences:",
            "ftp://example.org/",
            "https:",
            "https://",
            "words",
            "",
        ] {
            assert_eq!(place(url), Place::Refused, "{url}");
        }
    }

    #[test]
    fn an_agent_gives_full_addresses() {
        assert_eq!(address(" http://localhost:3000 "), Some("http://localhost:3000"));
        assert_eq!(address("about:blank"), Some("about:blank"));
        assert_eq!(address("localhost:3000"), None);
        assert_eq!(address("file:///tmp/a.html"), None);
    }
}

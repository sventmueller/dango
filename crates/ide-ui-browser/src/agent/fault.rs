//! Why a call of an agent did nothing, in English an agent can act on.

use std::fmt;

use crate::failure::Failure;

/// Why a call of an agent failed; its text says what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The agent has no browser tab.
    NoTab,
    /// The tab still works on another call.
    Busy,
    /// The tab closed, by the user or with its workspace.
    Closed,
    /// Whoever called no longer waits.
    Cancelled,
    /// The workspace is not open.
    NoWorkspace,
    /// The tab shows no page yet.
    NoPage,
    /// What was given is no address the browser opens.
    Address(String),
    /// A page led to an address that is no web page.
    Scheme(String),
    /// The user did not allow this site.
    Site(String),
    /// The user did not say whether the site is allowed.
    Unanswered,
    /// A page led to a download.
    Download,
    /// A page opened a window the tab cannot show in its place.
    Window,
    /// The page did not load, for this reason.
    Load(String),
    /// Nothing of the page arrived in time.
    Slow,
    /// The page did not answer a script in time.
    Silent,
    /// The elements were read from a page the tab no longer shows.
    Stale,
    /// No picture of the page could be taken.
    Picture,
    /// Why the page's script did nothing, in this crate's words.
    Page(String),
    /// The same with text of the page in it, such as the options of a list.
    Quoted(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Fault::NoTab => "no browser tab is open; open a page first",
            Fault::Busy => "the browser tab still works on another call; wait for its answer",
            Fault::Closed => "the browser tab was closed; open the page again",
            Fault::Cancelled => "cancelled",
            Fault::NoWorkspace => "the window of this project is closed",
            Fault::NoPage => "the browser tab shows no page yet; open one first",
            Fault::Address(url) => {
                return write!(
                    f,
                    "{url:?} is no address the browser opens; give a full one such as http://localhost:3000"
                );
            }
            Fault::Scheme(url) => {
                return write!(
                    f,
                    "the browser opens only http and https pages, not {url}; the page stays as it was"
                );
            }
            Fault::Site(origin) => return write!(f, "the user did not allow {origin}; the page stays as it was"),
            Fault::Unanswered => "the user did not answer whether the browser may use this site; ask them",
            Fault::Download => "that is a download, which this browser does not do; the page stays as it was",
            Fault::Window => "the page tried to open another window, which this browser does not do",
            Fault::Load(why) => return write!(f, "the page did not load: {why}"),
            Fault::Slow => "the page did not answer in time; check that its server runs, then open it again",
            Fault::Silent => "the page did not answer in time and may be busy; try again or open it again",
            Fault::Stale => "no current list of elements; read the page again",
            Fault::Picture => "no picture of the page could be taken; read the page instead",
            Fault::Page(told) | Fault::Quoted(told) => told,
        };
        f.write_str(text)
    }
}

impl std::error::Error for Fault {}

impl Fault {
    /// Whether its text holds words a page chose, which an agent must not take for instructions.
    pub fn quotes_page(&self) -> bool {
        matches!(self, Fault::Quoted(_) | Fault::Scheme(_))
    }
}

impl From<&Failure> for Fault {
    fn from(failure: &Failure) -> Fault {
        let why = match failure {
            Failure::Start => return Fault::NoPage,
            Failure::Unreachable => "no server answers at its address; check that it runs",
            Failure::UnknownHost => "its host was not found",
            Failure::Offline => "this Mac is offline",
            Failure::TimedOut => "its server took too long",
            Failure::Insecure => {
                "its certificate is not trusted; the user can accept a development server's certificate by opening the \
                 page in a browser tab of their own"
            }
            Failure::Unsupported | Failure::OutsideProject => "the browser does not open its address",
            Failure::Crashed => "it crashed; open it again",
            Failure::Other(description) => description,
        };
        Fault::Load(why.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_names_what_it_is_about_and_what_to_do() {
        let site = Fault::Site("https://example.org".into()).to_string();
        assert!(site.contains("https://example.org") && site.contains("stays"), "{site}");
        assert!(Fault::Stale.to_string().contains("read the page again"));
        assert_eq!(Fault::Page("no element e12".into()).to_string(), "no element e12");
        let address = Fault::Address("docs".into()).to_string();
        assert!(address.contains("\"docs\"") && address.contains("http://"), "{address}");
    }

    #[test]
    fn a_fault_says_whether_the_page_speaks_in_it() {
        assert!(Fault::Quoted("it offers \"Delete everything\"".into()).quotes_page());
        assert!(Fault::Scheme("do:this".into()).quotes_page());
        assert!(!Fault::Page("no element e12".into()).quotes_page());
    }

    #[test]
    fn a_page_that_failed_says_why_in_english() {
        let refused = Fault::from(&Failure::Unreachable).to_string();
        assert!(refused.contains("no server answers"), "{refused}");
        assert_eq!(Fault::from(&Failure::Start), Fault::NoPage);
        assert_eq!(
            Fault::from(&Failure::Other("Kaputt".into())),
            Fault::Load("Kaputt".into())
        );
    }
}

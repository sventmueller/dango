//! The scripts an agent's calls run in its page, in a world of their own that the page's scripts cannot reach.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, Message};
use objc2_foundation::{NSDictionary, NSError, NSString};
use objc2_web_kit::{WKContentWorld, WKWebView};

use super::Fault;
use crate::web;
use ide_ui_common::util::{guarded, ns};

const READ: &str = include_str!("read.js");
const ACT: &str = include_str!("act.js");
const SCROLL: &str = include_str!("scroll.js");
/// The characters a reading of a page has at most, without the lines that name the page.
const TEXT_LIMIT: usize = 39_000;

/// Where to scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// The world of the scripts, whose globals WebKit drops with the last reference to it, so a tab keeps it.
pub(super) fn world(mtm: MainThreadMarker) -> Retained<WKContentWorld> {
    // SAFETY: Asks for a world by its name on the main thread.
    unsafe { WKContentWorld::worldWithName(&ns("agent"), mtm) }
}

/// A script with its arguments.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Script {
    source: &'static str,
    arguments: Vec<(&'static str, String)>,
}

impl Script {
    pub(super) fn read() -> Script {
        Script {
            source: READ,
            arguments: vec![("room", TEXT_LIMIT.to_string())],
        }
    }

    pub(super) fn click(element: &str) -> Script {
        Script::act("click", element, "", false)
    }

    pub(super) fn type_text(element: &str, text: &str, submit: bool) -> Script {
        Script::act("type", element, text, submit)
    }

    fn act(action: &str, element: &str, text: &str, submit: bool) -> Script {
        let submit = if submit { "yes" } else { "no" };
        Script {
            source: ACT,
            arguments: vec![
                ("action", action.to_string()),
                ("element", element_id(element)),
                ("text", text.to_string()),
                ("submit", submit.to_string()),
            ],
        }
    }

    pub(super) fn scroll(direction: Direction) -> Script {
        let direction = match direction {
            Direction::Up => "up",
            Direction::Down => "down",
        };
        Script {
            source: SCROLL,
            arguments: vec![("direction", direction.to_string())],
        }
    }

    /// Runs the script in the main frame of `web` and in `world`; `done` gets what it answered, or nothing once the page is gone.
    pub(super) fn run(&self, web: &WKWebView, world: &WKContentWorld, done: impl Fn(Result<String, Fault>) + 'static) {
        let keys: Vec<Retained<NSString>> = self.arguments.iter().map(|(key, _)| ns(key)).collect();
        let keys: Vec<&NSString> = keys.iter().map(|key| &**key).collect();
        let values: Vec<Retained<AnyObject>> = (self.arguments.iter())
            .map(|(_, value)| ns(value).into_super().into_super())
            .collect();
        let arguments = NSDictionary::from_retained_objects(&keys, &values);
        let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
            guarded((), || {
                // SAFETY: WebKit hands over the script's result and error, or nil, valid for the duration of the call.
                let (result, error) = unsafe { (result.as_ref(), error.as_ref()) };
                let told = result.and_then(|value| value.downcast_ref::<NSString>());
                done(match told {
                    Some(told) => answer(&told.to_string()),
                    None => Err(broken(error)),
                });
            });
        });
        let web = web.retain();
        // SAFETY: The arguments are plain strings, and WebKit copies the block; the script gets a world of its own.
        unsafe {
            web.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &ns(self.source),
                Some(&arguments),
                None,
                world,
                Some(&handler),
            );
        }
    }
}

/// What a script that threw or lost its page left to say.
fn broken(error: Option<&NSError>) -> Fault {
    let told = error.and_then(|error| web::error_detail(error, &ns("WKJavaScriptExceptionMessage")));
    match told {
        Some(told) => Fault::Quoted(format!("the page could not be used: {}", cut(&told, 300))),
        None => Fault::Page("the page went away meanwhile; read it again".to_string()),
    }
}

/// What a script answered: `+` and its text, or why it did nothing after `-`, or after `~` where that quotes the page.
fn answer(told: &str) -> Result<String, Fault> {
    if let Some(text) = told.strip_prefix('+') {
        return Ok(text.to_string());
    }
    Err(match told.strip_prefix('~') {
        Some(why) => Fault::Quoted(why.to_string()),
        None => Fault::Page(told.trim_start_matches('-').to_string()),
    })
}

/// The id of an element as an agent may give it, such as `[e12]`.
fn element_id(given: &str) -> String {
    let id = given.trim().trim_start_matches('[').trim_end_matches(']');
    cut(id, 20)
}

/// `text` with at most `limit` characters, and a mark where it was cut.
pub(super) fn cut(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

/// What an agent gets of a page titled `title` at `url` whose script read `text`.
pub(super) fn reading(title: &str, url: &str, text: &str) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "Title: {}\nURL: {}\n\n{}",
        cut(&title, 200),
        cut(url, 600),
        // The script counts UTF-16 units, so this cuts nothing it kept.
        cut(text, TEXT_LIMIT + 200)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_at_characters_and_says_so() {
        assert_eq!(cut("äöü", 3), "äöü");
        assert_eq!(cut("äöü", 2), "äö…");
        assert_eq!(cut("", 0), "");
    }

    #[test]
    fn a_reading_names_its_page_and_stays_in_bounds() {
        assert_eq!(
            reading(" My\n page ", "http://localhost/", "# Hello"),
            "Title: My page\nURL: http://localhost/\n\n# Hello"
        );
        let long = reading(&"t".repeat(5000), &"u".repeat(5000), &"x".repeat(100_000));
        assert!(long.chars().count() <= 40_200, "{}", long.chars().count());
    }

    #[test]
    fn a_script_says_what_it_did_or_why_not() {
        assert_eq!(answer("+"), Ok(String::new()));
        assert_eq!(answer("+-5 °C"), Ok("-5 °C".into()));
        assert_eq!(
            answer("-no element e12; read the page again"),
            Err(Fault::Page("no element e12; read the page again".into()))
        );
        assert_eq!(answer("~it offers \"a\""), Err(Fault::Quoted("it offers \"a\"".into())));
    }

    #[test]
    fn an_element_is_known_with_and_without_its_brackets() {
        let click = Script::click(" [e12] ");
        assert_eq!(click, Script::click("e12"));
        assert_eq!(click.arguments[1], ("element", "e12".to_string()));
    }

    #[test]
    fn typed_text_goes_to_the_script_as_it_is() {
        let script = Script::type_text("e1", "a\"b\\\n</script>", true);
        assert_eq!(script.arguments[2].1, "a\"b\\\n</script>");
        assert_eq!(script.arguments[3], ("submit", "yes".to_string()));
    }
}

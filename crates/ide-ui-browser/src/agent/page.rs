//! The scripts an agent's calls run in its page, in a world of their own that the page's scripts cannot reach.

use std::borrow::Cow;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_foundation::{NSDictionary, NSError, NSString};
use objc2_web_kit::{WKContentWorld, WKWebView};

use super::Fault;
use crate::web;
use ide_ui_common::util::{guarded, ns};

/// The characters a reading of a page has at most, without the lines that name the page.
pub(super) const TEXT_LIMIT: usize = 39_000;

/// The world of the scripts, whose globals WebKit drops with the last reference to it, so a tab keeps it.
pub(super) fn world(mtm: MainThreadMarker) -> Retained<WKContentWorld> {
    // SAFETY: Asks for a world by its name on the main thread.
    unsafe { WKContentWorld::worldWithName(&ns("agent"), mtm) }
}

/// A script with its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Script {
    pub(super) source: Cow<'static, str>,
    pub(super) arguments: Vec<(&'static str, String)>,
    /// Whether it runs beside the page's own scripts, whose variables it sees, instead of in the agent's world.
    pub(super) in_page: bool,
}

impl Script {
    pub(super) fn new(source: &'static str, arguments: Vec<(&'static str, String)>) -> Script {
        Script {
            source: Cow::Borrowed(source),
            arguments,
            in_page: false,
        }
    }

    /// Whether it is about an element the page was read for.
    pub(super) fn names_element(&self) -> bool {
        (self.arguments.iter()).any(|(name, value)| matches!(*name, "element" | "agentElement") && !value.is_empty())
    }

    /// Runs the script in the main frame of `web`, in `world` unless it belongs in the page's; `done` gets what it
    /// answered, or nothing once the page is gone.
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
        // SAFETY: The world every page has, asked for on the main thread.
        let of_page = self.in_page.then(|| unsafe { WKContentWorld::pageWorld(web.mtm()) });
        let world = of_page.as_deref().unwrap_or(world);
        // SAFETY: The arguments are plain strings, and WebKit copies the block.
        unsafe {
            web.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &ns(&self.source),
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
        Some(told) if told.starts_with("SyntaxError") => {
            Fault::Unparsed(format!("the script cannot be read: {}", cut(&told, 300)))
        }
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
pub(super) fn element_id(given: &str) -> String {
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
}

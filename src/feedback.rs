//! The Help menu's way from the app to the project on GitHub, as in Splat.

use std::cell::RefCell;

use ide_product::REPOSITORY;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSProcessInfo, NSString, NSURL};

use crate::context::AppContext;
use crate::util::ns;

/// A page of the project on GitHub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Problem,
    Idea,
    Repository,
}

/// The pages the self-test asked for, which it records instead of starting a browser.
#[derive(Default)]
pub(crate) struct Opened(RefCell<Vec<String>>);

/// Opens `page` in the user's browser, where they are signed in to GitHub, rather than in a browser tab.
pub(crate) fn open(cx: &AppContext, page: Page) {
    let address = address(page);
    if cfg!(feature = "selftest") && std::env::var_os("IDE_SELFTEST").is_some() {
        return cx.feedback().0.borrow_mut().push(address);
    }
    if let Some(url) = NSURL::URLWithString(&ns(&address)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Opens the problem form with `report` in its first field, cut short where the address would grow too long.
pub(crate) fn open_with_report(cx: &AppContext, report: &str) {
    let address = format!(
        "{}&happened={}",
        problem_form(),
        query_value(&fenced(report), REPORT_ROOM)
    );
    if cfg!(feature = "selftest") && std::env::var_os("IDE_SELFTEST").is_some() {
        return cx.feedback().0.borrow_mut().push(address);
    }
    if let Some(url) = NSURL::URLWithString(&ns(&address)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// How many characters of the address the report may take; GitHub refuses addresses of about 8,000 and more.
const REPORT_ROOM: usize = 6000;

fn fenced(report: &str) -> String {
    format!("```\n{}\n```", report.trim_end())
}

/// `text` encoded for a query, as much of it as fits in `room` characters, with `…` where it was cut.
fn query_value(text: &str, room: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let mut encoded = String::new();
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            encoded.push(c);
        } else {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
        if out.len() + encoded.len() > room.saturating_sub(ELLIPSIS.len()) {
            out.push_str(ELLIPSIS);
            break;
        }
        out.push_str(&encoded);
    }
    out
}

/// `…`, encoded.
const ELLIPSIS: &str = "%E2%80%A6";

pub(crate) fn address(page: Page) -> String {
    match page {
        Page::Problem => problem_form(),
        Page::Idea => format!("{REPOSITORY}/discussions/new?category=ideas"),
        Page::Repository => REPOSITORY.to_string(),
    }
}

/// The problem form with what the app knows about itself filled in.
fn problem_form() -> String {
    let version = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&ns("CFBundleShortVersionString"))
        .and_then(|v| v.downcast::<NSString>().ok())
        .map(|v| v.to_string())
        .unwrap_or_default();
    let system = NSProcessInfo::processInfo().operatingSystemVersion();
    let macos = format!(
        "{}.{}.{}",
        system.majorVersion, system.minorVersion, system.patchVersion
    );
    problem_address(&version, &macos, cfg!(target_arch = "aarch64"))
}

/// GitHub fills the fields of `.github/ISSUE_TEMPLATE/bug.yml` from the query by their ids.
fn problem_address(version: &str, macos: &str, apple_silicon: bool) -> String {
    let mac = if apple_silicon { "Apple%20Silicon" } else { "Intel" };
    format!("{REPOSITORY}/issues/new?template=bug.yml&version={version}&macos={macos}&mac={mac}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_problem_form_is_filled_in_by_the_ids_of_its_fields() {
        assert_eq!(
            problem_address("0.2.2", "27.2.0", true),
            format!("{REPOSITORY}/issues/new?template=bug.yml&version=0.2.2&macos=27.2.0&mac=Apple%20Silicon")
        );
        assert!(problem_address("0.2.2", "27.2.0", false).ends_with("&mac=Intel"));
        let form = include_str!("../.github/ISSUE_TEMPLATE/bug.yml");
        for id in ["id: version", "id: macos", "id: mac"] {
            assert!(form.contains(id), "{id}");
        }
    }

    #[test]
    fn a_report_goes_into_the_first_field_encoded_and_cut_to_fit() {
        assert_eq!(query_value("a b&c=ü", 100), "a%20b%26c%3D%C3%BC");
        let long = "x".repeat(10_000);
        let cut = query_value(&long, REPORT_ROOM);
        assert!(cut.len() <= REPORT_ROOM && cut.ends_with(ELLIPSIS), "{}", cut.len());
        assert!(include_str!("../.github/ISSUE_TEMPLATE/bug.yml").contains("id: happened"));
    }

    #[test]
    fn the_feature_form_is_a_category_the_discussion_templates_know() {
        assert!(address(Page::Idea).ends_with("?category=ideas"));
        assert!(include_str!("../.github/DISCUSSION_TEMPLATE/ideas.yml").contains("body:"));
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

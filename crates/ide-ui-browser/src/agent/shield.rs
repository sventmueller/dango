//! What keeps the pages an agent on another machine sees from reaching servers on this Mac: WebKit asks the app about
//! pages and frames only, so rules of its own refuse every other request, also of scripts, sockets and redirects.

use std::cell::Cell;

use block2::RcBlock;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_foundation::{NSError, NSURL};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};

use super::Fault;
use super::view::AgentView;
use crate::web;
use ide_ui_common::util::{guarded, ns};

const NAME: &str = "agent-this-mac";

/// The hosts that are this Mac, as WebKit writes them once it parsed an address: `127.1` and `0x7f.1` are `127.0.0.1` by
/// then. Its rules know neither alternatives nor counts.
const HOSTS: [&str; 6] = [
    r"([^/?#]*[.@])?localhost\.?[:/]",
    r"([^/?#]*@)?127\.[0-9.]+[:/]",
    r"([^/?#]*@)?0\.0\.0\.0[:/]",
    r"([^/?#]*@)?\[::1?\]",
    r"([^/?#]*@)?\[::(ffff:)?7f[0-9a-f][0-9a-f]:[0-9a-f]+\]",
    r"([^/?#]*@)?\[::(ffff:)?0:[0-9a-f]+\]",
];

fn rules() -> String {
    let rules = HOSTS.map(|host| {
        let filter = format!("^[a-z]+://{host}").replace('\\', "\\\\");
        format!(r#"{{"trigger":{{"url-filter":"{filter}"}},"action":{{"type":"block"}}}}"#)
    });
    format!("[{}]", rules.join(","))
}

/// Loads `url` in `view` once the rules hold there, and nothing where WebKit does not take them; whether `url` is an
/// address.
pub(super) fn raise_and_load(view: &AgentView, url: &str) -> bool {
    if NSURL::URLWithString(&ns(url)).is_none() {
        return false;
    }
    let (call, url) = (view.call(), url.to_string());
    // The call would count as settled while nothing loads yet.
    view.ivars().asking.set(view.ivars().asking.get() + 1);
    raise(view, move |view, holds| {
        view.ivars().asking.set(view.ivars().asking.get().saturating_sub(1));
        view.ivars().shielded.set(holds);
        if view.call() != call {
            return;
        }
        if holds {
            web::load(view.web(), &url);
        } else {
            let why = "WebKit did not take the rules that keep its page from the servers on the user's Mac";
            view.held_back(Fault::Load(why.to_string()));
        }
    });
    true
}

fn raise(view: &AgentView, then: impl FnOnce(&AgentView, bool) + 'static) {
    // SAFETY: Asks for the app's own store on the main thread.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(MainThreadMarker::from(view)) }) else {
        return then(view, false);
    };
    let (view, then) = (Weak::from(view), Cell::new(Some(then)));
    let handler = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
        guarded((), || {
            let (Some(view), Some(then)) = (view.load(), then.take()) else {
                return;
            };
            // SAFETY: WebKit hands over the list and the error, or nil, valid for the duration of the call.
            let (list, error) = unsafe { (list.as_ref(), error.as_ref()) };
            if let Some(error) = error {
                ide_core::diag::report("keeping an agent's pages from this Mac", error);
            }
            if let Some(list) = list {
                // SAFETY: The view's own content controller, on the main thread, where WebKit calls this block.
                unsafe {
                    let controller = view.web().configuration().userContentController();
                    controller.addContentRuleList(list);
                }
            }
            then(&view, list.is_some());
        });
    });
    // SAFETY: Every argument is there, and WebKit copies the block, which it calls once on the main thread.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&ns(NAME)),
            Some(&ns(&rules())),
            Some(&handler),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_are_json_without_what_webkit_refuses() {
        let rules = rules();
        assert!(rules.contains(r#""^[a-z]+://([^/?#]*@)?127\\.[0-9.]+[:/]""#), "{rules}");
        assert_eq!(rules.matches("\"block\"").count(), HOSTS.len());
        assert!(!rules.contains(['|', '\n']));
    }
}

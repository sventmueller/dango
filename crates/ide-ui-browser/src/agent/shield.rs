//! What keeps the pages an agent on another machine sees from reaching servers on this Mac: WebKit asks the app about
//! pages and frames only, so rules of its own refuse every other request, also of scripts, sockets and redirects. Names
//! that lead here are the business of the `gate`.

use std::cell::Cell;

use block2::RcBlock;
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, Message};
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

/// The rules, which spare the `ports` of `127.0.0.1` that lead to the agent's own machine.
fn rules(ports: &[u16]) -> String {
    let blocked = HOSTS.map(|host| {
        let filter = format!("^[a-z]+://{host}").replace('\\', "\\\\");
        format!(r#"{{"trigger":{{"url-filter":"{filter}"}},"action":{{"type":"block"}}}}"#)
    });
    let spared = ports.iter().map(|port| {
        let filter = format!(r"^[a-z]+://127\\.0\\.0\\.1:{port}[/?#]");
        format!(r#"{{"trigger":{{"url-filter":"{filter}"}},"action":{{"type":"ignore-previous-rules"}}}}"#)
    });
    let rules: Vec<String> = blocked.into_iter().chain(spared).collect();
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
        view.ivars().shield.is_up.set(holds);
        if view.call() != call {
            return;
        }
        if holds {
            web::load(view.web(), &url);
        } else {
            let why = "WebKit did not take what keeps its page from the servers on the user's Mac";
            view.held_back(Fault::Load(why.to_string()));
        }
    });
    true
}

/// Has the rules `list` hold in `view`, and for the pages its own open later.
pub(super) fn put_up(view: &AgentView, list: &WKContentRuleList) {
    // SAFETY: The view's own content controller, on the main thread, which holds no lists but these.
    unsafe {
        let controller = view.web().configuration().userContentController();
        controller.removeAllContentRuleLists();
        controller.addContentRuleList(list);
    };
    *view.ivars().shield.rules.borrow_mut() = Some(list.retain());
}

fn raise(view: &AgentView, then: impl FnOnce(&AgentView, bool) + 'static) {
    if view.ivars().shield.gate.get().is_none() {
        return then(view, false);
    }
    // SAFETY: Asks for the app's own store on the main thread.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(MainThreadMarker::from(view)) }) else {
        return then(view, false);
    };
    let ports = view.ivars().shield.ports.borrow().clone();
    let rules = rules(&ports);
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
                put_up(&view, list);
                view.ivars().shield.open_ports.replace(ports.clone());
            }
            then(&view, list.is_some());
        });
    });
    // SAFETY: Every argument is there, and WebKit copies the block, which it calls once on the main thread.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&ns(NAME)),
            Some(&ns(&rules)),
            Some(&handler),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_are_json_without_what_webkit_refuses() {
        let rules = rules(&[40123]);
        assert!(rules.contains(r#""^[a-z]+://([^/?#]*@)?127\\.[0-9.]+[:/]""#), "{rules}");
        assert_eq!(rules.matches("\"block\"").count(), HOSTS.len());
        let spared = r##"{"trigger":{"url-filter":"^[a-z]+://127\\.0\\.0\\.1:40123[/?#]"},"action":{"type":"ignore-previous-rules"}}]"##;
        assert!(rules.ends_with(spared), "{rules}");
        assert!(!rules.contains(['|', '\n']));
    }
}

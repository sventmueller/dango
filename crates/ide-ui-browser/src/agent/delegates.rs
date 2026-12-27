//! What a page in an agent's tab may do: move only to sites the app allows, on every way there, and neither download,
//! open windows, show panels nor get a login.

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker};
use objc2_foundation::{
    NSString, NSURL, NSURLAuthenticationChallenge, NSURLCredential, NSURLSessionAuthChallengeDisposition,
};
use objc2_web_kit::{WKNavigationAction, WKNavigationActionPolicy, WKNavigationResponse, WKNavigationResponsePolicy};

use super::page::cut;
use super::site::{self, Place};
use super::view::AgentView;
use super::{Fault, Part};
use crate::{trust, web};
use ide_browser::address;
use ide_ui_common::back::Back;
use ide_ui_common::constant;
use ide_ui_common::util::main_soon;

/// The longest part of an address a fault quotes, in characters.
const QUOTED: usize = 200;

/// A question that is answered exactly once, with no where it is dropped: WebKit raises an exception when it never
/// hears about a navigation.
struct Verdict(Option<Box<dyn FnOnce(bool)>>);

impl Verdict {
    fn new(answer: impl FnOnce(bool) + 'static) -> Verdict {
        Verdict(Some(Box::new(answer)))
    }

    fn give(mut self, allowed: bool) {
        if let Some(answer) = self.0.take() {
            answer(allowed);
        }
    }
}

impl Drop for Verdict {
    fn drop(&mut self) {
        if let Some(answer) = self.0.take() {
            answer(false);
        }
    }
}

fn text_of(url: Option<Retained<NSURL>>) -> String {
    url.and_then(|url| url.absoluteString())
        .map(|url| url.to_string())
        .unwrap_or_default()
}

impl AgentView {
    /// Asks the app whether the site `origin` is allowed; `then` runs exactly once.
    pub(super) fn ask(&self, origin: String, then: impl FnOnce(bool) + 'static) {
        self.ivars().asking.set(self.ivars().asking.get() + 1);
        let view = Weak::from(self);
        let verdict = Verdict::new(move |allowed| {
            if let Some(view) = view.load() {
                view.ivars().asking.set(view.ivars().asking.get().saturating_sub(1));
            }
            then(allowed);
        });
        let allow = self.ivars().allow.borrow().clone();
        allow(Part::Page, origin, Box::new(move |allowed| verdict.give(allowed)));
    }

    /// Lets a frame show `url` where its site is allowed already; else its place stays empty and the agent's console
    /// says so.
    fn pass_frame(&self, url: &str, verdict: Verdict) {
        let Place::Site(origin) = site::place(url) else {
            let shows = address::scheme_of(url).is_some_and(|scheme| address::is_web_scheme(&scheme));
            return verdict.give(shows);
        };
        let (view, site) = (Weak::from(self), origin.clone());
        let allow = self.ivars().allow.borrow().clone();
        let decide = move |allowed| {
            verdict.give(allowed);
            if let Some(view) = view.load().filter(|_| !allowed) {
                let note =
                    format!("not shown, as its site is not allowed yet: {origin}. Open that address to ask for it.");
                view.ivars().log.add("frame", &note);
            }
        };
        allow(Part::Frame, site, Box::new(decide));
    }

    /// Lets the page on its way to the site `origin` through once the app allows it.
    fn pass(&self, origin: String, verdict: Verdict) {
        let (view, call) = (Weak::from(self), self.call());
        self.ask(origin.clone(), move |allowed| {
            let view = view.load();
            if let Some(view) = view.as_ref().filter(|_| allowed) {
                *view.ivars().passed.borrow_mut() = Some(origin.clone());
            }
            verdict.give(allowed);
            // The answer may come after its call was taken back and another began.
            if let Some(view) = view.filter(|view| !allowed && view.call() == call) {
                view.held_back(Fault::Site(origin));
            }
        });
    }

    pub(super) fn decide_navigation(
        &self,
        action: &WKNavigationAction,
        handler: RcBlock<dyn Fn(WKNavigationActionPolicy)>,
    ) {
        let verdict = Verdict::new(move |allowed| {
            handler.call((if allowed {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        });
        // SAFETY: The action, its request and its frame are valid while WebKit asks about them.
        let (url, download, frame) = unsafe {
            (
                text_of(action.request().URL()),
                action.shouldPerformDownload(),
                action.targetFrame().map(|frame| frame.isMainFrame()),
            )
        };
        if frame == Some(false) {
            if download {
                return verdict.give(false);
            }
            return self.pass_frame(&url, verdict);
        }
        if download {
            verdict.give(false);
            return self.held_back(Fault::Download);
        }
        match site::place(&url) {
            Place::Refused => {
                verdict.give(false);
                self.held_back(Fault::Scheme(cut(&url, QUOTED)));
            }
            // A new window opens in place of this page, which asks about its site then.
            _ if frame.is_none() => verdict.give(true),
            Place::Blank => verdict.give(true),
            Place::Site(origin) => self.pass(origin, verdict),
        }
    }

    /// Decides on the page that answered, whose site is asked for again where it is not the one that was let through,
    /// as after a redirect WebKit did not ask about.
    pub(super) fn decide_arrival(
        &self,
        response: &WKNavigationResponse,
        handler: RcBlock<dyn Fn(WKNavigationResponsePolicy)>,
    ) {
        let verdict = Verdict::new(move |allowed| {
            handler.call((if allowed {
                WKNavigationResponsePolicy::Allow
            } else {
                WKNavigationResponsePolicy::Cancel
            },));
        });
        // SAFETY: The response is valid while WebKit asks about it.
        let (main_frame, url) = unsafe { (response.isForMainFrame(), text_of(response.response().URL())) };
        if !main_frame {
            return self.pass_frame(&url, verdict);
        }
        if web::decide_response(response) != WKNavigationResponsePolicy::Allow {
            verdict.give(false);
            return self.held_back(Fault::Download);
        }
        match site::place(&url) {
            Place::Blank => verdict.give(true),
            Place::Site(origin) => {
                let passed = self.ivars().passed.borrow().as_deref() == Some(origin.as_str());
                if passed {
                    verdict.give(true);
                } else {
                    self.pass(origin, verdict);
                }
            }
            Place::Refused => {
                verdict.give(false);
                self.held_back(Fault::Scheme(cut(&url, QUOTED)));
            }
        }
    }

    /// Shows what a page wants to open in a window of its own in its place, unless that is a form it sends.
    pub(super) fn window_wanted(&self, action: &WKNavigationAction) {
        // SAFETY: The action and its request are valid while WebKit asks for the window.
        let request = unsafe { action.request() };
        let url = text_of(request.URL());
        let gets = request.HTTPMethod().is_none_or(|method| method.to_string() == "GET");
        if !gets || !matches!(site::place(&url), Place::Site(_)) {
            return self.held_back(Fault::Window);
        }
        let tab = self.tab();
        let back = Back::new(self.agents(), MainThreadMarker::from(self));
        // WebKit still works on the call that asks for the window.
        main_soon(move || {
            back.with(|agents| {
                let view = agents.open().into_iter().find(|view| view.tab() == tab);
                if let Some(view) = view {
                    view.load(&url);
                }
            });
        });
    }

    /// Notes for the agent that a page showed a panel, which nobody sees.
    pub(super) fn panel_wanted(&self, kind: &str, message: &NSString, answer: &str) {
        self.ivars().log.add(kind, &format!("{message} ({answer})"));
    }

    /// The answer to a server that asks who it talks to: only a development server's certificate the user accepted
    /// passes beside those macOS trusts, and no login does.
    pub(super) fn answer_challenge(
        &self,
        challenge: &NSURLAuthenticationChallenge,
    ) -> (NSURLSessionAuthChallengeDisposition, Option<Retained<NSURLCredential>>) {
        let trust = constant!(objc2_foundation::NSURLAuthenticationMethodServerTrust);
        match trust::unwrapped(challenge) {
            Some(challenge) if &*challenge.protectionSpace().authenticationMethod() == trust => {
                trust::answer(&self.agents().certificates, &challenge)
            }
            _ => (NSURLSessionAuthChallengeDisposition::RejectProtectionSpace, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::Verdict;

    #[test]
    fn a_question_is_answered_once_and_with_no_when_nobody_does() {
        let answers = Rc::new(RefCell::new(vec![]));
        let ask = || {
            let answers = Rc::clone(&answers);
            Verdict::new(move |allowed| answers.borrow_mut().push(allowed))
        };
        ask().give(true);
        ask().give(false);
        drop(ask());
        assert_eq!(*answers.borrow(), [true, false, false]);
    }
}

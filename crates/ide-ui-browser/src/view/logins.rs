//! What a page's server asks of the user: a login for its form or for HTTP, and trust in its certificate.

use ide_browser::address;
use ide_ui_common::constant;
use objc2::rc::{Retained, Weak};
use objc2_foundation::{NSString, NSURLAuthenticationChallenge, NSURLCredential, NSURLSessionAuthChallengeDisposition};
use splat_i18n::t;

use super::BrowserView;
use crate::{autofill, dialogs, trust};

impl BrowserView {
    /// Where the tab's panels with text fields show.
    pub(super) fn place(&self) -> dialogs::Place {
        dialogs::Place {
            window: self.window(),
            #[cfg(feature = "selftest")]
            dialogs: std::rc::Rc::clone(&self.browser().dialogs),
        }
    }

    /// Asks for a login, which macOS AutoFill can offer, and writes it into the page's form; the page must still
    /// show the same host when it arrives.
    pub(crate) fn fill_login(&self) {
        let Some(url) = self.current_url() else { return };
        let scheme = address::scheme_of(&url);
        let Some(page) = address::origin(&url)
            .filter(|_| matches!(scheme.as_deref(), Some("http" | "https")))
            .and_then(|origin| origin.split_once("://").map(|(_, authority)| authority.to_string()))
        else {
            return;
        };
        let host = address::host_of(&url).unwrap_or_else(|| page.clone());
        let plain = scheme.as_deref() == Some("http") && !address::is_local(&url);
        let protocol = format!("{}:", scheme.as_deref().unwrap_or_default());
        let view = Weak::from(self);
        dialogs::fill_login(&self.place(), &host, plain, move |user, password| {
            let Some(view) = view.load() else { return };
            let weak = Weak::from(&*view);
            autofill::fill(&view.web(), &protocol, &page, &user, &password, move |filled| {
                if filled == 0
                    && let Some(view) = weak.load()
                {
                    view.parts().notice.show_login(t(
                        "Auf dieser Seite gibt es kein Anmeldeformular, oder sie hat inzwischen gewechselt.",
                    ));
                }
            });
        });
    }

    /// Answers an authentication challenge of the page's server through `done`, now or once the user did.
    pub(super) fn answer_challenge(
        &self,
        challenge: &NSURLAuthenticationChallenge,
        done: block2::RcBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
    ) {
        let Some(challenge) = trust::unwrapped(challenge) else {
            let default = NSURLSessionAuthChallengeDisposition::PerformDefaultHandling;
            done.call((default, std::ptr::null_mut()));
            return;
        };
        let method = challenge.protectionSpace().authenticationMethod();
        let is = |known: &NSString| &*method == known;
        if is(constant!(objc2_foundation::NSURLAuthenticationMethodServerTrust)) {
            let (disposition, credential) = trust::answer(&self.browser().certificates, &challenge);
            let pointer = credential
                .as_ref()
                .map_or(std::ptr::null_mut(), |c| Retained::as_ptr(c).cast_mut());
            done.call((disposition, pointer));
        } else if is(constant!(objc2_foundation::NSURLAuthenticationMethodHTTPBasic))
            || is(constant!(objc2_foundation::NSURLAuthenticationMethodHTTPDigest))
        {
            dialogs::login(&self.place(), &challenge, done);
        } else {
            done.call((
                NSURLSessionAuthChallengeDisposition::RejectProtectionSpace,
                std::ptr::null_mut(),
            ));
        }
    }

    /// Accepts the certificate of the development server whose page failed, and asks for the page again.
    pub(crate) fn proceed(&self) {
        if self
            .current_url()
            .is_some_and(|url| trust::accept(&self.browser().certificates, &url))
        {
            self.reload_page();
        }
    }
}

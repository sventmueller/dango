//! What the self-test reads from and does with the parts of `discard.rs`, kept out of its production code.

use super::*;
use objc2_foundation::NSObjectProtocol;

impl BrowserView {
    /// Whether the tab's web view went.
    pub(crate) fn is_discarded(&self) -> bool {
        self.ivars()
            .parts
            .get()
            .is_some_and(|parts| parts.web.borrow().is_none())
    }

    /// Looks into the page as a tab out of view for `DISCARD_AFTER` does, letting its web view go where the page
    /// allows it and the tab is out of view.
    pub(crate) fn discard_now(&self) {
        let away = Instant::now().checked_sub(DISCARD_AFTER).unwrap_or_else(Instant::now);
        self.ivars().discard.away_since.set(Some(away));
        self.look();
    }

    /// The process number of the WebContent process of the tab's web view, if it has one.
    pub(crate) fn web_content_pid(&self) -> Option<i32> {
        let web = self.live_web()?;
        let selector = objc2::sel!(_webProcessIdentifier);
        if !web.respondsToSelector(selector) {
            return None;
        }
        // SAFETY: WebKit's private getter of a pid_t, checked above to exist; a view without a process answers 0.
        let pid: i32 = unsafe { objc2::msg_send![&*web, _webProcessIdentifier] };
        (pid > 0).then_some(pid)
    }
}

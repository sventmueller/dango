//! Self-test hooks of the question about a new iPhone.

use objc2::MainThreadMarker;
use objc2_app_kit::NSWindow;

use super::phones::Asked;
use super::{AppContext, ask, change};

/// Shows the question about an iPhone called `name` on `window` and remembers the answer, as a new one would have it.
pub(crate) fn ask_about_iphone(cx: &AppContext, mtm: MainThreadMarker, window: &NSWindow, name: &str) {
    let asked = Asked {
        phone: "selftest".to_owned(),
        public: format!("spki-sha256:3f2a91c0{}", "0".repeat(56)),
        name: name.to_owned(),
    };
    let back = cx.back();
    ask::show(mtm, window, &asked.clone(), move |allowed| {
        back.with(|cx| change(cx, |phones| phones.answer(&asked, allowed, super::seconds())));
    });
}

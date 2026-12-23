//! A tab's web view, and letting it go while the tab stays out of view, as Safari discards background tabs: hidden
//! workspaces keep their tabs (E202), and each web view keeps a WebContent process. After `DISCARD_AFTER` out of view
//! the web view goes unless its page plays media or holds form input the user changed; the tab keeps its address,
//! title, back and forward list and scroll position, and builds the web view again once it shows or is asked to do
//! something, loading the page anew.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSWindowOrderingMode;
use objc2_foundation::{NSArray, NSError, NSNumber, NSObjectNSKeyValueObserverRegistration, NSTimer};
use objc2_web_kit::{WKContentWorld, WKWebView};

use super::{BrowserView, NSKeyValueObservingOptions, NSObject, OBSERVED, ProtocolObject, observation, web};
use ide_browser::address::{self, Address};
use ide_ui_common::util::{activate, guarded, ns};
#[cfg(feature = "selftest")]
mod selftest_probe;

/// How long a tab stays out of view before its web view goes.
const DISCARD_AFTER: Duration = Duration::from_secs(30 * 60);
/// How often a tab with a web view looks whether it is out of view.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// Answers where the page may go and where it is scrolled to (`discard_probe.js`).
const PROBE: &str = include_str!("discard_probe.js");

/// What a tab keeps to let its web view go and build it again.
#[derive(Default)]
pub(super) struct Discard {
    /// Since when the tab is out of view, as it last looked.
    away_since: Cell<Option<Instant>>,
    /// What the page showed when its web view went.
    saved: RefCell<Option<Saved>>,
    /// Where to scroll once the page built again loaded.
    scroll: Cell<Option<(f64, f64)>>,
    /// A look into the page is under way.
    probing: Cell<bool>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

impl Drop for Discard {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.get_mut().take() {
            timer.invalidate();
        }
    }
}

struct Saved {
    state: web::State,
    /// WebKit's record of the back and forward list and the scroll positions.
    interaction: Option<Retained<AnyObject>>,
}

/// Has `view`, whose web view was just built, look every `LOOK_EVERY` whether it stayed out of view long enough.
pub(super) fn watch(view: &BrowserView) {
    let discard = &view.ivars().discard;
    if discard.timer.borrow().is_some() {
        return;
    }
    let weak = Weak::from(view);
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| {
        guarded((), || {
            if let Some(view) = weak.load() {
                view.look();
            }
        });
    });
    // SAFETY: The block holds the view weakly and the main run loop fires it on the main thread; `Discard` invalidates
    // the timer when the view goes.
    let timer =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(LOOK_EVERY.as_secs_f64(), true, &block) };
    timer.setTolerance(LOOK_EVERY.as_secs_f64() / 4.0);
    *discard.timer.borrow_mut() = Some(timer);
}

/// Whether `view` shows: in the selected tab of a window on a screen. A window covered by others counts, so a page
/// beside another app is not discarded; a hidden workspace's window is ordered out or off every screen.
fn on_screen(view: &BrowserView) -> bool {
    !ide_ui_common::panel::out_of_view(view)
        && view
            .window()
            .is_some_and(|window| ide_ui_common::util::window_in_front(&window) && window.screen().is_some())
}

impl BrowserView {
    pub(super) fn web(&self) -> Retained<WKWebView> {
        if let Some(web) = self.parts().web.borrow().as_ref() {
            return web.clone();
        }
        self.restore()
    }

    /// The page's web view while it has one, without building it.
    pub(super) fn live_web(&self) -> Option<Retained<WKWebView>> {
        self.ivars().parts.get()?.web.borrow().clone()
    }

    /// What the page shows, from its web view or as it was when the web view went.
    pub(super) fn page_state(&self) -> Option<web::State> {
        if let Some(web) = self.live_web() {
            return Some(web::state(&web));
        }
        let saved = self.ivars().discard.saved.borrow();
        saved.as_ref().map(|saved| web::State {
            loading: false,
            ..saved.state.clone()
        })
    }

    /// Makes this view the delegate of `web` and has it follow the page.
    pub(super) fn attach_web(&self, web: &WKWebView) {
        // SAFETY: WebKit holds both delegates weakly, and `detach_web` clears them before this view or `web` goes.
        unsafe {
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            web.setUIDelegate(Some(ProtocolObject::from_ref(self)));
        }
        let observer: &NSObject = self;
        for key in OBSERVED {
            // SAFETY: `detach_web` removes the observation first; the context marks it as this view's.
            unsafe {
                web.addObserver_forKeyPath_options_context(
                    observer,
                    &ns(key),
                    NSKeyValueObservingOptions::empty(),
                    observation(),
                );
            }
        }
    }

    /// Undoes `attach_web`.
    pub(super) fn detach_web(&self, web: &WKWebView) {
        let observer: &NSObject = self;
        for key in OBSERVED {
            // SAFETY: `attach_web` registered this view for exactly these key paths with this context.
            unsafe { web.removeObserver_forKeyPath_context(observer, &ns(key), observation()) };
        }
        // SAFETY: Clearing the delegates asks for nothing.
        unsafe {
            web.setNavigationDelegate(None);
            web.setUIDelegate(None);
        }
    }

    /// Notes whether the tab is in view, and lets its web view go once it stayed out of view `DISCARD_AFTER`.
    fn look(&self) {
        self.look_after(DISCARD_AFTER);
    }

    /// Lets the web view go if the tab stayed out of view for `after`, as under memory pressure (E315); a tab not
    /// yet seen out of view starts its time now.
    pub(crate) fn look_after(&self, after: Duration) {
        let discard = &self.ivars().discard;
        let Some(web) = self.live_web() else { return };
        if on_screen(self) {
            discard.away_since.set(None);
            return;
        }
        let since = discard.away_since.get().unwrap_or_else(Instant::now);
        discard.away_since.set(Some(since));
        if since.elapsed() < after || discard.probing.get() || self.ivars().failure.borrow().is_some() {
            return;
        }
        discard.probing.set(true);
        let weak = Weak::from(self);
        let handler = block2::RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            guarded((), || {
                let Some(view) = weak.load() else { return };
                view.ivars().discard.probing.set(false);
                // SAFETY: WebKit hands over the script's result, or nil, valid for the duration of the call.
                let scroll = unsafe { result.as_ref() }.and_then(scroll_of);
                if let Some(scroll) = scroll
                    && !on_screen(&view)
                {
                    view.discard(scroll);
                }
            });
        });
        // SAFETY: A script without arguments in the main frame; the client world runs it where the page's scripts may
        // not run and keeps them from replacing what it calls. A page it cannot read answers nil and stays.
        unsafe {
            web.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &ns(PROBE),
                None,
                None,
                &WKContentWorld::defaultClientWorld(self.mtm()),
                Some(&handler),
            );
        }
    }

    /// Lets the web view go, keeping what builds it again, which happens once the tab shows.
    fn discard(&self, scroll: (f64, f64)) {
        let Some(parts) = self.ivars().parts.get() else { return };
        let Some(web) = parts.web.borrow_mut().take() else {
            return;
        };
        let state = web::state(&web);
        // SAFETY: A plain property of a view on the main thread, available from macOS 12, below the app's minimum.
        let interaction = unsafe { web.interactionState() };
        self.detach_web(&web);
        // SAFETY: Stopping a load asks for nothing.
        unsafe { web.stopLoading() };
        web.removeFromSuperview();
        drop(web);
        self.ivars().discard.scroll.set(Some(scroll));
        *self.ivars().discard.saved.borrow_mut() = Some(Saved { state, interaction });
        let weak = Weak::from(self);
        ide_ui_common::panel::when_first_shown(self, move || {
            if let Some(view) = weak.load() {
                drop(view.web());
            }
        });
    }

    /// Builds the web view again after `discard`, loads the page it showed, and returns the web view.
    pub(super) fn restore(&self) -> Retained<WKWebView> {
        let parts = self.parts();
        let mtm = self.mtm();
        let web = web::new_view(mtm, &web::configuration(mtm));
        self.addSubview_positioned_relativeTo(&web, NSWindowOrderingMode::Below, Some(parts.failure.view()));
        web.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            web.topAnchor()
                .constraintEqualToAnchor(&parts.notice.view().bottomAnchor()),
            web.leadingAnchor().constraintEqualToAnchor(&self.leadingAnchor()),
            web.trailingAnchor().constraintEqualToAnchor(&self.trailingAnchor()),
            web.bottomAnchor().constraintEqualToAnchor(&self.bottomAnchor()),
        ]);
        self.attach_web(&web);
        *parts.web.borrow_mut() = Some(web.clone());
        let discard = &self.ivars().discard;
        discard.away_since.set(None);
        let saved = discard.saved.borrow_mut().take();
        let Some(Saved { state, interaction }) = saved else {
            return web;
        };
        let url = state.url.unwrap_or_default();
        match interaction {
            // A file page needs the read access `go` grants it, which the record does not hold.
            Some(interaction) if address::scheme_of(&url).as_deref() != Some("file") => {
                // SAFETY: The record came from a web view's `interactionState`; setting it loads its current page.
                unsafe { web.setInteractionState(Some(&interaction)) };
            }
            _ if !url.is_empty() => self.go(Address::of_url(&url)),
            _ => {}
        }
        self.refresh();
        web
    }

    /// A page finished loading: one built again returns to where it was scrolled.
    pub(super) fn loaded(&self) {
        let Some((x, y)) = self.ivars().discard.scroll.take() else {
            return;
        };
        let Some(web) = self.live_web() else { return };
        let script = format!("window.scrollTo({x}, {y})");
        // SAFETY: A script of two numbers in the main frame, without a completion handler.
        unsafe { web.evaluateJavaScript_completionHandler(&ns(&script), None) };
    }
}

/// The scroll position in the probe's answer `[x, y]`; none where the page may not go.
fn scroll_of(result: &AnyObject) -> Option<(f64, f64)> {
    let pair = result.downcast_ref::<NSArray>()?;
    let number = |index: usize| {
        pair.objectAtIndex(index)
            .downcast_ref::<NSNumber>()
            .map(NSNumber::as_f64)
    };
    (pair.count() == 2).then(|| Some((number(0)?, number(1)?)))?
}

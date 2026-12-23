//! The view of a browser tab: the navigation row, the page below it, and the native page that stands in for it.

use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::c_void;
use std::path::PathBuf;
use std::rc::Rc;

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSEvent, NSMenu, NSMenuItem, NSMenuItemValidation, NSTextFieldDelegate,
    NSTextView, NSView, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSKeyValueObservingOptions, NSObjectProtocol, NSString, NSURL,
    NSURLAuthenticationChallenge, NSURLCredential, NSURLSessionAuthChallengeDisposition,
};
use objc2_web_kit::{
    WKDownload, WKDownloadDelegate, WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction,
    WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy, WKOpenPanelParameters,
    WKPermissionDecision, WKSecurityOrigin, WKUIDelegate, WKWebView, WKWebViewConfiguration, WKWebpagePreferences,
    WKWindowFeatures,
};
use splat_i18n::t;

use super::controls::Controls;
use super::failure::{Failure, FailurePage};
use super::notice::Notice;
use super::rules::Rules;
use super::{dialogs, downloads, trust, web};
use ide_browser::address::{self, Address};
use ide_ui_common::constant;
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::workspace_host::{TabId, Tabs, Trust, Workspace, WorkspaceId};
use navigation::{Handler, Undecided};

pub(crate) use state::BrowserTabs;
pub use state::State;

mod building;
mod discard;
mod logins;
mod navigation;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod state;

/// The longest tab title, in characters.
pub(crate) const TITLE_LIMIT: usize = 32;

/// The properties of the web view the controls follow.
const OBSERVED: [&str; 5] = ["title", "URL", "loading", "canGoBack", "canGoForward"];

/// Tells this view's observations apart from those of its superclass.
static OBSERVATION: u8 = 0;

fn observation() -> *mut c_void {
    std::ptr::addr_of!(OBSERVATION).cast_mut().cast()
}

struct Parts {
    /// None while the tab is discarded.
    web: RefCell<Option<Retained<WKWebView>>>,
    controls: Controls,
    failure: FailurePage,
    notice: Notice,
    /// Items that are never shown and only give the tab its shortcuts.
    shortcuts: Retained<NSMenu>,
}

/// What loads an address into a tab that waited to show.
pub type Loader = Box<dyn FnOnce(&str)>;

/// What a tab restored out of view does once it first shows.
pub(crate) enum Wake {
    Go(Address),
    /// Runs with what loads a page into the tab, for a page whose server starts only then.
    Run(Box<dyn FnOnce(Loader)>),
}

/// The browser around a tab: the app's rules, and the other tabs.
pub(crate) trait Around: Rules {
    /// Opens `url` from a link of `opener`'s page in a new tab beside it.
    fn open_tab_beside(&self, opener: &BrowserView, url: &str);
    /// A tab for a page that `opener`'s page opens with `window.open` or `target=_blank`; WebKit loads it into the web
    /// view this returns, which keeps the page's link to its opener.
    fn open_popup(&self, opener: &BrowserView, configuration: &WKWebViewConfiguration) -> Option<Retained<WKWebView>>;
    /// Closes the tab of `view` once WebKit is done with the call that asked for it.
    fn close_later(&self, view: &BrowserView);
    /// Shows `address` in `view` once WebKit is done with the navigation it cancelled for it.
    fn go_later(&self, view: &BrowserView, address: Address);
}

pub(crate) struct Ivars {
    /// The browser's state, which lists the tab.
    browser: Rc<State>,
    around: &'static dyn Around,
    workspace: WorkspaceId,
    key: String,
    tab: Cell<Option<TabId>>,
    /// Built when the tab first shows, or when it is asked to do something.
    parts: OnceCell<Parts>,
    waiting: RefCell<Option<Wake>>,
    /// What was last asked for, which the field shows until the page has an address, and "Try Again" asks again.
    asked: RefCell<Option<Address>>,
    failure: RefCell<Option<Failure>>,
    /// The tab title last set, so an unchanged one is not set again.
    title: RefCell<String>,
    discard: discard::Discard,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; `Drop` only detaches the view from its web view and field.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEBrowserView"]
    #[ivars = Ivars]
    pub(crate) struct BrowserView;

    // SAFETY: NSObjectProtocol asks nothing of a subclass of NSObject.
    unsafe impl NSObjectProtocol for BrowserView {}

    // SAFETY: The method below has the selector's signature, as AppKit calls it on the main thread.
    unsafe impl NSControlTextEditingDelegate for BrowserView {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> bool {
            guarded(false, || self.field_command(command))
        }
    }

    // SAFETY: The protocol's methods are all optional and none is implemented here.
    unsafe impl NSTextFieldDelegate for BrowserView {}

    // SAFETY: The method below has the selector's signature, as AppKit calls it on the main thread.
    unsafe impl NSMenuItemValidation for BrowserView {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            guarded(true, || self.validate(item.action()))
        }
    }

    // SAFETY: Each method below has its selector's signature and calls every completion handler exactly once.
    unsafe impl WKNavigationDelegate for BrowserView {
        #[unsafe(method(webView:decidePolicyForNavigationAction:preferences:decisionHandler:))]
        fn decide_action(
            &self,
            _web: &WKWebView,
            action: &WKNavigationAction,
            preferences: &WKWebpagePreferences,
            handler: &Handler,
        ) {
            guarded((), || self.decide_navigation(Undecided::new(self, action, preferences, handler)));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _web: &WKWebView,
            response: &WKNavigationResponse,
            handler: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            let policy = guarded(WKNavigationResponsePolicy::Allow, || web::decide_response(response));
            handler.call((policy,));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_became_download(&self, _web: &WKWebView, _action: &WKNavigationAction, download: &WKDownload) {
            guarded((), || web::adopt_download(download, &self.downloads()));
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_became_download(
            &self,
            _web: &WKWebView,
            _response: &WKNavigationResponse,
            download: &WKDownload,
        ) {
            guarded((), || web::adopt_download(download, &self.downloads()));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>) {
            guarded((), || self.hide_failure());
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>) {
            guarded((), || self.loaded());
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail_provisional(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            guarded((), || self.failed(error));
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn content_ended(&self, _web: &WKWebView) {
            guarded((), || self.show_failure(Failure::Crashed, self.current_url()));
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn authentication_challenge(
            &self,
            _web: &WKWebView,
            challenge: &NSURLAuthenticationChallenge,
            done: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
        ) {
            let done = done.copy();
            let fallback = done.clone();
            let answered = guarded(false, || {
                self.answer_challenge(challenge, done);
                true
            });
            if !answered {
                fallback.call((NSURLSessionAuthChallengeDisposition::RejectProtectionSpace, std::ptr::null_mut()));
            }
        }
    }

    // SAFETY: Each method below has its selector's signature and calls every completion handler exactly once.
    unsafe impl WKUIDelegate for BrowserView {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _web: &WKWebView,
            configuration: &WKWebViewConfiguration,
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            guarded(None, || self.around().open_popup(self, configuration))
        }

        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, _web: &WKWebView) {
            guarded((), || self.around().close_later(self));
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn run_alert(&self, _web: &WKWebView, message: &NSString, frame: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
            let asked = guarded(false, || {
                dialogs::alert(self.window().as_deref(), message, frame, done);
                true
            });
            // WebKit raises an exception when a panel's completion handler is never called.
            if !asked {
                done.call(());
            }
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn run_confirm(
            &self,
            _web: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(Bool)>,
        ) {
            let asked = guarded(false, || {
                dialogs::confirm(self.window().as_deref(), message, frame, done);
                true
            });
            if !asked {
                done.call((Bool::NO,));
            }
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn run_prompt(
            &self,
            _web: &WKWebView,
            question: &NSString,
            default: Option<&NSString>,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let asked = guarded(false, || {
                dialogs::prompt(self.window().as_deref(), question, default, frame, done);
                true
            });
            if !asked {
                done.call((std::ptr::null_mut(),));
            }
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn run_open_panel(
            &self,
            _web: &WKWebView,
            parameters: &WKOpenPanelParameters,
            _frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            let asked = guarded(false, || {
                dialogs::choose_files(self.window().as_deref(), parameters, done);
                true
            });
            if !asked {
                done.call((std::ptr::null_mut(),));
            }
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media_capture(
            &self,
            _web: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _kind: WKMediaCaptureType,
            decide: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            // The app declares no camera or microphone use, so macOS would end it on the first access.
            decide.call((WKPermissionDecision::Deny,));
        }
    }

    impl BrowserView {
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let shows = !self.isHiddenOrHasHiddenAncestor();
            let shortcuts = || {
                self.ivars()
                    .parts
                    .get()
                    .is_some_and(|parts| parts.shortcuts.performKeyEquivalent(event))
            };
            shows
                && (guarded(false, shortcuts)
                    // SAFETY: NSView's own implementation, which offers the event to the subviews.
                    || unsafe { msg_send![super(self), performKeyEquivalent: event] })
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            key_path: Option<&NSString>,
            object: Option<&AnyObject>,
            change: Option<&NSDictionary<NSString, AnyObject>>,
            context: *mut c_void,
        ) {
            if guarded(false, || context == observation()) {
                guarded((), || self.refresh());
                return;
            }
            // SAFETY: NSView's own implementation, with the arguments key-value observing passed.
            unsafe {
                let _: () = msg_send![
                    super(self),
                    observeValueForKeyPath: key_path,
                    ofObject: object,
                    change: change,
                    context: context
                ];
            }
        }

        #[unsafe(method(ideBrowserBack:))]
        fn back_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || web::go_back(&self.web()));
        }

        #[unsafe(method(ideBrowserForward:))]
        fn forward_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || web::go_forward(&self.web()));
        }

        #[unsafe(method(ideBrowserReloadOrStop:))]
        fn reload_or_stop_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(web) = self.live_web().filter(|web| web::state(web).loading) {
                    web::stop(&web);
                } else {
                    self.reload_page();
                }
            });
        }

        #[unsafe(method(ideBrowserReload:))]
        fn reload_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.reload_page());
        }

        #[unsafe(method(ideBrowserRetry:))]
        fn retry_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.reload_page());
        }

        #[unsafe(method(ideBrowserFocusAddress:))]
        fn focus_address_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.focus_address());
        }

        #[unsafe(method(ideBrowserOpenExternally:))]
        fn open_externally_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_externally());
        }

        #[unsafe(method(ideBrowserFillLogin:))]
        fn fill_login_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.fill_login());
        }

        #[unsafe(method(ideBrowserProceed:))]
        fn proceed_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.proceed());
        }

        #[unsafe(method(ideBrowserShowDownload:))]
        fn show_download_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.parts().notice.reveal());
        }

        #[unsafe(method(ideBrowserCloseNotice:))]
        fn close_notice_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.parts().notice.close());
        }
    }
);

impl Drop for BrowserView {
    fn drop(&mut self) {
        let Some(parts) = self.ivars().parts.get() else { return };
        if let Some(web) = parts.web.borrow().as_deref() {
            self.detach_web(web);
        }
        // SAFETY: Clearing the delegate asks for nothing.
        unsafe { parts.controls.field.setDelegate(None) };
    }
}

impl BrowserView {
    fn parts(&self) -> &Parts {
        if self.ivars().parts.get().is_none() {
            self.wake();
        }
        #[expect(
            clippy::expect_used,
            reason = "the line before builds the parts when they are missing"
        )]
        let parts = self.ivars().parts.get().expect("`wake` builds the parts");
        parts
    }

    pub(crate) fn key(&self) -> &str {
        &self.ivars().key
    }

    pub(crate) fn tab(&self) -> Option<TabId> {
        self.ivars().tab.get()
    }

    pub(crate) fn set_tab(&self, id: TabId) {
        self.ivars().tab.set(Some(id));
    }

    pub(crate) fn browser(&self) -> &Rc<State> {
        &self.ivars().browser
    }

    fn around(&self) -> &'static dyn Around {
        self.ivars().around
    }

    /// The delegate of the downloads the tab's page starts.
    fn downloads(&self) -> Retained<ProtocolObject<dyn WKDownloadDelegate>> {
        let state = self.browser();
        let tabs: std::rc::Weak<State> = Rc::downgrade(state);
        downloads::delegate(&state.downloads, self.around(), tabs, self.mtm())
    }

    pub(crate) fn workspace_id(&self) -> WorkspaceId {
        self.ivars().workspace
    }

    /// The page's web view, built again where the tab was discarded.
    pub(crate) fn web_view(&self) -> Retained<WKWebView> {
        self.web()
    }

    /// Whether `web` is the page of this tab, without building one.
    pub(crate) fn shows_web(&self, web: &WKWebView) -> bool {
        self.live_web().is_some_and(|own| std::ptr::eq(&*own, web))
    }

    fn project_root(&self) -> Option<PathBuf> {
        Workspace::new(self.workspace_id()).project_root()
    }

    fn is_trusted(&self) -> bool {
        Workspace::new(self.workspace_id()).is_trusted()
    }

    /// The address of the page, or of what was asked for while there is none or it failed.
    pub(crate) fn current_url(&self) -> Option<String> {
        if self.ivars().failure.borrow().is_none()
            && let Some(url) = self.page_state().and_then(|state| state.url)
        {
            return Some(url);
        }
        self.asked_url()
    }

    fn asked_url(&self) -> Option<String> {
        match self.ivars().asked.borrow().as_ref()? {
            Address::Url(url) => Some(url.clone()),
            Address::File(path) => NSURL::fileURLWithPath(&ns(&path.to_string_lossy()))
                .absoluteString()
                .map(|s| s.to_string()),
        }
    }

    /// Shows `address`: a web page, a file of the workspace's folder, or the reason it does not.
    pub(crate) fn go(&self, address: Address) {
        self.ivars().waiting.take();
        let web = self.web();
        *self.ivars().asked.borrow_mut() = Some(address.clone());
        match &address {
            Address::Url(url) => {
                let scheme = address::scheme_of(url).unwrap_or_default();
                if !address::is_web_scheme(&scheme) || !web::load(&web, url) {
                    self.show_failure(Failure::Unsupported, Some(url.clone()));
                }
            }
            Address::File(path) => self.go_to_file(path),
        }
        self.refresh();
    }

    /// Takes the tab to `address` again. On the same local server the page it shows reloads when `address` names
    /// the server or that page, and another page of it loads; another site's page that already shows stays.
    pub(crate) fn revisit(&self, address: Address) {
        let current = self.current_url();
        let same = current
            .as_ref()
            .is_some_and(|url| address::key_of(url) == address.key());
        match &address {
            Address::Url(url) if same && address::is_local(url) => {
                if address::is_origin_only(url) || current.as_deref() == Some(url.as_str()) {
                    self.reload_page();
                } else {
                    self.go(address);
                }
            }
            _ if same => {}
            _ => self.go(address),
        }
    }

    /// Reloads the page, or asks again for what failed.
    pub(crate) fn reload_page(&self) {
        // A tab that waits to show loads its page fresh once it does.
        if self.ivars().parts.get().is_none() {
            return;
        }
        if self.ivars().failure.borrow().is_none() {
            // A discarded tab loads its page again as it is built.
            match self.live_web() {
                Some(web) => web::reload(&web),
                None => drop(self.web()),
            }
            return;
        }
        let asked = self.ivars().asked.borrow().clone();
        if let Some(asked) = asked {
            self.go(asked);
        }
    }

    /// Shows the page that invites an address, with the field focused.
    pub(crate) fn start_empty(&self) {
        self.show_failure(Failure::Start, None);
        self.focus_address();
    }

    pub(crate) fn focus_address(&self) {
        let field = &self.parts().controls.field;
        if let Some(window) = self.window() {
            window.makeFirstResponder(Some(field));
        }
        // SAFETY: Selecting the field's text asks for nothing; a nil sender is allowed.
        unsafe { field.selectText(None) };
    }

    fn field_command(&self, command: Sel) -> bool {
        let field = &self.parts().controls.field;
        if command == sel!(insertNewline:) {
            let engine = self.around().search_engine();
            if let Some(address) = address::resolve(&field.stringValue().to_string(), engine) {
                self.go(address);
                if let Some(window) = self.window() {
                    window.makeFirstResponder(Some(&*self.web()));
                }
            }
            return true;
        }
        if command == sel!(cancelOperation:) {
            field.setStringValue(&ns(&self.current_url().unwrap_or_default()));
            if let Some(editor) = field.currentEditor() {
                // SAFETY: The field's editor selects its text; a nil sender is allowed.
                unsafe { editor.selectAll(None) };
            }
            return true;
        }
        false
    }

    /// Runs the browser command `action` from the menu bar.
    pub(super) fn perform(&self, action: Sel) {
        if action == sel!(ideBrowserBack:) {
            web::go_back(&self.web());
        } else if action == sel!(ideBrowserForward:) {
            web::go_forward(&self.web());
        } else if action == sel!(ideBrowserReload:) {
            self.reload_page();
        } else if action == sel!(ideBrowserFocusAddress:) {
            self.focus_address();
        }
    }

    pub(super) fn validate(&self, action: Option<Sel>) -> bool {
        let (back, forward) = self
            .page_state()
            .map_or((false, false), |state| (state.back, state.forward));
        match action {
            Some(action) if action == sel!(ideBrowserBack:) => back,
            Some(action) if action == sel!(ideBrowserForward:) => forward,
            _ => true,
        }
    }

    fn open_externally(&self) {
        let Some(url) = self.current_url().and_then(|url| NSURL::URLWithString(&ns(&url))) else {
            return;
        };
        let text = url.absoluteString().map(|s| s.to_string()).unwrap_or_default();
        if address::opens_externally(&text, self.around().limits().only_pages_open_outside) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }

    /// Tells in the tab that `file` finished downloading.
    pub(super) fn downloaded(&self, file: &NSURL) {
        self.parts().notice.show_download(file);
    }

    fn failed(&self, error: &NSError) {
        let Some(failure) = Failure::of_error(error) else {
            return;
        };
        let key = constant!(objc2_foundation::NSURLErrorFailingURLErrorKey);
        let url = web::error_detail(error, key).or_else(|| self.asked_url());
        self.show_failure(failure, url);
    }

    /// Shows the native page for `failure` at `url`, which "Try Again" then asks for.
    fn show_failure(&self, failure: Failure, url: Option<String>) {
        let parts = self.parts();
        let proceed = failure == Failure::Insecure
            && url
                .as_deref()
                .is_some_and(|url| trust::can_accept(&self.browser().certificates, url));
        parts.failure.show(&failure, url.as_deref(), proceed);
        let web = self.live_web();
        let focused = web.as_ref().is_some_and(|web| holds_focus(web));
        if let Some(web) = web {
            web.setHidden(true);
        }
        if let Some(url) = url {
            *self.ivars().asked.borrow_mut() = Some(Address::of_url(&url));
        }
        *self.ivars().failure.borrow_mut() = Some(failure);
        self.refresh();
        // AppKit hands the focus of a view that hides to the next one in the window, such as the commit message.
        if focused {
            self.focus_address();
        }
    }

    fn hide_failure(&self) {
        let parts = self.parts();
        parts.failure.hide();
        if let Some(web) = self.live_web() {
            web.setHidden(false);
        }
        *self.ivars().failure.borrow_mut() = None;
        self.refresh();
    }

    /// Brings the controls and the tab title in line with the page.
    fn refresh(&self) {
        let Some(parts) = self.ivars().parts.get() else { return };
        let Some(state) = self.page_state() else { return };
        let controls = &parts.controls;
        let url = self.current_url();
        if controls.field.currentEditor().is_none() {
            controls.field.setStringValue(&ns(url.as_deref().unwrap_or_default()));
        }
        controls.back.setEnabled(state.back);
        controls.forward.setEnabled(state.forward);
        controls.reload.setEnabled(state.loading || url.is_some());
        controls.set_loading(state.loading);
        let pages_only = self.around().limits().only_pages_open_outside;
        let external = url
            .as_deref()
            .is_some_and(|url| address::opens_externally(url, pages_only));
        controls.external.setEnabled(external);
        let web_page = url
            .as_deref()
            .and_then(address::scheme_of)
            .is_some_and(|scheme| matches!(scheme.as_str(), "http" | "https"));
        controls
            .login
            .setEnabled(web_page && self.ivars().failure.borrow().is_none());
        self.update_title(&state);
    }

    fn update_title(&self, state: &web::State) {
        let failed = self.ivars().failure.borrow().is_some();
        let title = if failed { "" } else { state.title.as_str() };
        let url = self.current_url();
        let title = address::tab_title(title, url.as_deref(), TITLE_LIMIT).unwrap_or_else(|| t("Browser").to_string());
        if *self.ivars().title.borrow() == title {
            return;
        }
        let Some(tab) = self.tab() else { return };
        if self.window().is_none() {
            return;
        }
        let workspace = Workspace::new(self.workspace_id());
        if workspace.is_open() {
            workspace.set_tab_title(tab, &title);
            *self.ivars().title.borrow_mut() = title;
        }
    }
}

/// Whether the keyboard focus of `view`'s window is in `view`.
fn holds_focus(view: &NSView) -> bool {
    let focus = view.window().and_then(|window| window.firstResponder());
    focus.is_some_and(|focus| {
        focus
            .downcast_ref::<NSView>()
            .is_some_and(|focus| focus.isDescendantOf(view))
    })
}

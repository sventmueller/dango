//! The view of an agent's tab: the navigation row, the page below it, and the native page that stands in for one that
//! did not load. The user can use it as any tab, under the same limits as the agent.

use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSLayoutConstraint, NSTextFieldDelegate, NSTextView, NSView,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSObjectProtocol, NSString, NSURL, NSURLAuthenticationChallenge, NSURLCredential,
    NSURLSessionAuthChallengeDisposition,
};
use objc2_web_kit::{
    WKContentRuleList, WKContentWorld, WKDownload, WKFrameInfo, WKMediaCaptureType, WKNavigation, WKNavigationAction,
    WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy,
    WKOpenPanelParameters, WKPermissionDecision, WKSecurityOrigin, WKUIDelegate, WKWebView, WKWebViewConfiguration,
    WKWindowFeatures,
};
use splat_i18n::{t, tf};

use super::calls::Call;
use super::console::Log;
use super::files::Files;
use super::gate::Gate;
use super::network::{Mock, Traffic};
use super::saving::Saver;
use super::{Agents, Allow, Fault, Page, Who, shield};
use crate::controls::Controls;
use crate::dialogs::choose_files;
use crate::failure::{Failure, FailurePage};
use crate::host::host;
use crate::web::TITLE_LIMIT;
use crate::{observed, web};
use ide_browser::address::{self, Address};
use ide_ui_common::constant;
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::workspace_host::{TabId, Tabs, Workspace, WorkspaceId};

pub(super) struct Parts {
    pub(super) web: Retained<WKWebView>,
    pub(super) controls: Controls,
    pub(super) failure: FailurePage,
}

/// How the page's questions to its user are answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dialog {
    /// With OK instead of Cancel.
    pub accept: bool,
    /// What a question for a text gets, what it suggests where there is none.
    pub text: Option<String>,
}

/// What keeps the pages of an agent on another machine from this Mac's servers.
#[derive(Default)]
pub(super) struct Shield {
    /// Whether the rules hold, before which none of its pages loads.
    pub(super) is_up: Cell<bool>,
    /// The ports of this Mac its pages may reach, and those the rules in place let through.
    pub(super) ports: RefCell<Vec<u16>>,
    pub(super) open_ports: RefCell<Vec<u16>>,
    pub(super) rules: RefCell<Option<Retained<WKContentRuleList>>>,
    /// The way of its pages to the network, without which none loads.
    pub(super) gate: OnceCell<Rc<Gate>>,
}

impl Shield {
    pub(super) fn spare(&self, ports: Vec<u16>) {
        if let Some(gate) = self.gate.get() {
            gate.spare(&ports);
        }
        self.ports.replace(ports);
    }
}

/// The room the page takes in its tab.
#[derive(Default)]
pub(super) struct Room {
    /// What gives it all of the tab, and what gives it a size of its own instead.
    pub(super) edges: RefCell<Vec<Retained<NSLayoutConstraint>>>,
    pub(super) fixed: RefCell<Vec<Retained<NSLayoutConstraint>>>,
    /// The size the agent gave it.
    pub(super) size: Cell<Option<(f64, f64)>>,
}

pub(crate) struct Ivars {
    pub(super) agents: Rc<Agents>,
    pub(super) who: Who,
    /// The number the agent knows the tab by, and the one no other tab ever gets.
    pub(super) number: u64,
    pub(super) id: u64,
    /// When the agent last chose it, by the count of calls; the latest is the one its calls use.
    pub(super) chosen: Cell<u64>,
    /// The folder of the agent's downloads, which its tabs share.
    pub(super) files: Rc<Files>,
    pub(super) saver: OnceCell<Retained<Saver>>,
    pub(super) shield: Shield,
    pub(super) tab: Cell<Option<TabId>>,
    pub(super) allow: RefCell<Allow>,
    pub(super) parts: OnceCell<Parts>,
    pub(super) log: Rc<Log>,
    pub(super) traffic: Rc<Traffic>,
    pub(super) mocks: RefCell<Vec<Mock>>,
    pub(super) dialog: RefCell<Dialog>,
    pub(super) room: Room,
    pub(super) world: Retained<WKContentWorld>,
    pub(super) call: RefCell<Option<Call>>,
    /// How many questions about a site wait for their answer.
    pub(super) asking: Cell<usize>,
    /// The site allowed last for the page on its way.
    pub(super) passed: RefCell<Option<String>>,
    /// The address of the page that shows, as it arrived.
    pub(super) shown: RefCell<Option<String>>,
    /// What was last asked for, which "Try Again" asks again.
    pub(super) asked: RefCell<Option<String>>,
    /// How many pages arrived.
    pub(super) pages: Cell<u64>,
    /// `pages` as the page was last read, which its elements belong to.
    pub(super) read: Cell<Option<u64>>,
    pub(super) failure: RefCell<Option<Failure>>,
    /// What happened beside the page since the last call, for the next to tell.
    pub(super) aside: RefCell<Vec<String>>,
    /// What last kept a page from showing.
    pub(super) trouble: RefCell<Option<Fault>>,
    /// The tab title last set, so an unchanged one is not set again.
    pub(super) title: RefCell<String>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; `Drop` only detaches the view from its web view and field.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentBrowserView"]
    #[ivars = Ivars]
    pub(crate) struct AgentView;

    // SAFETY: NSObjectProtocol asks nothing of a subclass of NSObject.
    unsafe impl NSObjectProtocol for AgentView {}

    // SAFETY: The method below has the selector's signature, as AppKit calls it on the main thread.
    unsafe impl NSControlTextEditingDelegate for AgentView {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> bool {
            guarded(false, || self.field_command(command))
        }
    }

    // SAFETY: The protocol's methods are all optional and none is implemented here.
    unsafe impl NSTextFieldDelegate for AgentView {}

    // SAFETY: Each method below has its selector's signature and calls every completion handler exactly once.
    unsafe impl WKNavigationDelegate for AgentView {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_action(
            &self,
            _web: &WKWebView,
            action: &WKNavigationAction,
            handler: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let handler = handler.copy();
            guarded((), || self.decide_navigation(action, handler));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _web: &WKWebView,
            response: &WKNavigationResponse,
            handler: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            let handler = handler.copy();
            guarded((), || self.decide_arrival(response, handler));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_became_download(&self, _web: &WKWebView, _action: &WKNavigationAction, download: &WKDownload) {
            guarded((), || self.save(download));
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_became_download(
            &self,
            _web: &WKWebView,
            _response: &WKNavigationResponse,
            download: &WKDownload,
        ) {
            guarded((), || self.save(download));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>) {
            guarded((), || self.page_arrived());
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail_provisional(&self, _web: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            guarded((), || {
                if let Some(failure) = Failure::of_error(error) {
                    let key = constant!(objc2_foundation::NSURLErrorFailingURLErrorKey);
                    if let Some(url) = web::error_detail(error, key) {
                        *self.ivars().asked.borrow_mut() = Some(url);
                    }
                    self.show_failure(failure);
                }
            });
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn content_ended(&self, _web: &WKWebView) {
            guarded((), || self.show_failure(Failure::Crashed));
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn authentication_challenge(
            &self,
            _web: &WKWebView,
            challenge: &NSURLAuthenticationChallenge,
            done: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
        ) {
            let answered = guarded(false, || {
                let (disposition, credential) = self.answer_challenge(challenge);
                let pointer = credential
                    .as_ref()
                    .map_or(std::ptr::null_mut(), |credential| Retained::as_ptr(credential).cast_mut());
                done.call((disposition, pointer));
                true
            });
            if !answered {
                done.call((NSURLSessionAuthChallengeDisposition::RejectProtectionSpace, std::ptr::null_mut()));
            }
        }
    }

    // SAFETY: Each method below has its selector's signature and calls every completion handler exactly once.
    unsafe impl WKUIDelegate for AgentView {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _web: &WKWebView,
            configuration: &WKWebViewConfiguration,
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            guarded(None, || self.window_wanted(configuration))
        }

        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, _web: &WKWebView) {
            guarded((), || self.closes_itself());
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn run_alert(&self, _web: &WKWebView, message: &NSString, _frame: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
            guarded((), || self.note("alert", &message.to_string()));
            done.call(());
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn run_confirm(
            &self,
            _web: &WKWebView,
            message: &NSString,
            _frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(Bool)>,
        ) {
            let accepts = guarded(false, || self.panel_wanted("confirm", message).is_some());
            done.call((accepts.into(),));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn run_prompt(
            &self,
            _web: &WKWebView,
            question: &NSString,
            default: Option<&NSString>,
            _frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let text = guarded(None, || {
                let text = self.panel_wanted("prompt", question)?;
                Some(text.map_or_else(|| default.map_or_else(|| ns(""), Message::retain), |text| ns(&text)))
            });
            let pointer = (text.as_deref()).map_or(std::ptr::null_mut(), |text| std::ptr::from_ref(text).cast_mut());
            done.call((pointer,));
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn run_open_panel(
            &self,
            _web: &WKWebView,
            parameters: &WKOpenPanelParameters,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            // Without a call of the agent it is the user who clicked, so they choose as in any browser.
            let by_user = guarded(false, || {
                let by_user = self.ivars().call.borrow().is_none() && !self.isHiddenOrHasHiddenAncestor();
                if by_user {
                    choose_files(self.window().as_deref(), parameters, done);
                }
                by_user
            });
            if by_user {
                return;
            }
            let files = guarded(None, || self.files_wanted(parameters, frame));
            let pointer = (files.as_deref()).map_or(std::ptr::null_mut(), |files| std::ptr::from_ref(files).cast_mut());
            done.call((pointer,));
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
            decide.call((WKPermissionDecision::Deny,));
        }
    }

    impl AgentView {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            key_path: Option<&NSString>,
            object: Option<&AnyObject>,
            change: Option<&NSDictionary<NSString, AnyObject>>,
            context: *mut c_void,
        ) {
            if guarded(false, || context == observed::context()) {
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
            guarded((), || web::go_back(self.web()));
        }

        #[unsafe(method(ideBrowserForward:))]
        fn forward_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || web::go_forward(self.web()));
        }

        #[unsafe(method(ideBrowserReloadOrStop:))]
        fn reload_or_stop_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if web::state(self.web()).loading {
                    web::stop(self.web());
                } else {
                    self.reload_page();
                }
            });
        }

        #[unsafe(method(ideBrowserRetry:))]
        fn retry_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.reload_page());
        }
    }
);

impl Drop for AgentView {
    fn drop(&mut self) {
        self.give_up();
        if let Some(saver) = self.ivars().saver.get() {
            saver.stop(&self.ivars().files);
        }
        let Some(parts) = self.ivars().parts.get() else { return };
        observed::unfollow(&parts.web, self);
        // SAFETY: Clearing the delegates and stopping a load ask for nothing.
        unsafe {
            parts.web.setNavigationDelegate(None);
            parts.web.setUIDelegate(None);
            parts.web.stopLoading();
            parts.controls.field.setDelegate(None);
        }
    }
}

impl AgentView {
    fn parts(&self) -> &Parts {
        #[expect(
            clippy::expect_used,
            reason = "`open` builds the parts before anyone else has the view"
        )]
        let parts = self.ivars().parts.get().expect("`open` builds the parts");
        parts
    }

    pub(super) fn set_parts(&self, parts: Parts) {
        self.ivars().parts.get_or_init(|| parts);
    }

    pub(super) fn web(&self) -> &WKWebView {
        &self.parts().web
    }

    pub(super) fn who(&self) -> &Who {
        &self.ivars().who
    }

    pub(super) fn number(&self) -> u64 {
        self.ivars().number
    }

    pub(super) fn id(&self) -> u64 {
        self.ivars().id
    }

    pub(super) fn agents(&self) -> &Rc<Agents> {
        &self.ivars().agents
    }

    pub(super) fn tab(&self) -> Option<TabId> {
        self.ivars().tab.get()
    }

    pub(super) fn workspace_id(&self) -> WorkspaceId {
        self.ivars().who.workspace
    }

    pub(super) fn workspace(&self) -> Workspace {
        Workspace::new(self.workspace_id())
    }

    pub(super) fn allow_by(&self, allow: Allow) {
        *self.ivars().allow.borrow_mut() = allow;
    }

    /// The page the tab shows, not one still on its way.
    pub(super) fn page(&self) -> Page {
        let state = web::state(self.web());
        let shown = self.ivars().shown.borrow().clone();
        let url = if state.loading {
            shown.or(state.url)
        } else {
            state.url.or(shown)
        };
        Page {
            title: state.title,
            url: url.unwrap_or_default(),
            notes: Vec::new(),
        }
    }

    /// Asks the page at `url` to load; whether that is an address.
    pub(super) fn load(&self, url: &str) -> bool {
        *self.ivars().asked.borrow_mut() = Some(url.to_string());
        let ivars = self.ivars();
        let shield = &ivars.shield;
        let holds = shield.is_up.get() && *shield.ports.borrow() == *shield.open_ports.borrow();
        if ivars.who.machine.is_none() || holds {
            return web::load(self.web(), url);
        }
        shield::raise_and_load(self, url)
    }

    pub(super) fn reload_page(&self) {
        let failed = self.ivars().failure.borrow().is_some();
        let asked = self.ivars().asked.borrow().clone();
        match asked.filter(|_| failed) {
            Some(asked) => {
                self.load(&asked);
            }
            None => web::reload(self.web()),
        }
    }

    /// Another page shows, whose elements and console are new.
    fn page_arrived(&self) {
        let ivars = self.ivars();
        ivars.pages.set(ivars.pages.get() + 1);
        ivars.read.set(None);
        ivars.log.clear();
        ivars.traffic.clear();
        ivars.trouble.borrow_mut().take();
        *ivars.shown.borrow_mut() = web::state(self.web()).url;
        ivars.failure.borrow_mut().take();
        self.parts().failure.hide();
        self.web().setHidden(false);
        self.refresh();
    }

    /// Shows the native page for `failure`, which "Try Again" asks again for.
    fn show_failure(&self, failure: Failure) {
        let asked = self.ivars().asked.borrow().clone();
        self.parts().failure.show(&failure, asked.as_deref(), false);
        self.web().setHidden(true);
        let fault = Fault::from(&failure);
        *self.ivars().failure.borrow_mut() = Some(failure);
        self.held_back(fault);
    }

    fn field_command(&self, command: Sel) -> bool {
        let field = &self.parts().controls.field;
        if command == sel!(insertNewline:) {
            let typed = address::resolve(&field.stringValue().to_string(), host().search_engine());
            if let Some(Address::Url(url)) = typed {
                self.load(&url);
            }
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self.web()));
            }
            self.refresh();
            return true;
        }
        if command == sel!(cancelOperation:) {
            field.setStringValue(&ns(&self.page().url));
            if let Some(editor) = field.currentEditor() {
                // SAFETY: The field's editor selects its text; a nil sender is allowed.
                unsafe { editor.selectAll(None) };
            }
            return true;
        }
        false
    }

    /// Runs the browser command `action` from the menu bar.
    pub(crate) fn perform(&self, action: Sel) {
        if action == sel!(ideBrowserBack:) {
            web::go_back(self.web());
        } else if action == sel!(ideBrowserForward:) {
            web::go_forward(self.web());
        } else if action == sel!(ideBrowserReload:) {
            self.reload_page();
        } else if action == sel!(ideBrowserFocusAddress:) {
            let field = &self.parts().controls.field;
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(field));
            }
            // SAFETY: Selecting the field's text asks for nothing; a nil sender is allowed.
            unsafe { field.selectText(None) };
        }
    }

    pub(crate) fn validate(&self, action: Sel) -> bool {
        let state = web::state(self.web());
        if action == sel!(ideBrowserBack:) {
            state.back
        } else if action == sel!(ideBrowserForward:) {
            state.forward
        } else {
            true
        }
    }

    /// Brings the controls and the tab title in line with the page.
    pub(super) fn refresh(&self) {
        let Some(parts) = self.ivars().parts.get() else { return };
        let state = web::state(&parts.web);
        let failed = self.ivars().failure.borrow().is_some();
        let asked = self.ivars().asked.borrow().clone();
        let url = if failed { asked } else { state.url };
        let controls = &parts.controls;
        if controls.field.currentEditor().is_none() {
            controls.field.setStringValue(&ns(url.as_deref().unwrap_or_default()));
        }
        controls.back.setEnabled(state.back);
        controls.forward.setEnabled(state.forward);
        controls.reload.setEnabled(state.loading || url.is_some());
        controls.set_loading(state.loading);
        let title = if failed { "" } else { state.title.as_str() };
        self.set_title(address::tab_title(title, url.as_deref(), TITLE_LIMIT));
    }

    /// Titles the tab with its page's `title`, marked as an agent's.
    fn set_title(&self, title: Option<String>) {
        let title = match title {
            Some(title) => tf("Agent: {}", &[&title]),
            None => t("Browser des Agenten").to_string(),
        };
        let Some(tab) = self.tab().filter(|_| self.workspace().is_open()) else {
            return;
        };
        if *self.ivars().title.borrow() != title {
            self.workspace().set_tab_title(tab, &title);
            *self.ivars().title.borrow_mut() = title;
        }
    }
}

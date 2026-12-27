//! What a page wrote to its console since it loaded: a script in the page's own world hands each message over, so the
//! page can also make some up, but reach nothing else.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebViewConfiguration,
};

use super::page::cut;
use ide_ui_common::util::{guarded, ns};

const SCRIPT: &str = include_str!("console.js");
/// The handler's name in `console.js`.
const HANDLER: &str = "agentConsole";
const KEPT: usize = 200;
const LENGTH: usize = 2000;

/// The last messages of a page.
#[derive(Default)]
pub(super) struct Log {
    lines: RefCell<VecDeque<String>>,
}

impl Log {
    /// Keeps a message of the script: its level, a line break and its text.
    fn hear(&self, message: &str) {
        let (level, text) = message.split_once('\n').unwrap_or(("log", message));
        let level = ["info", "warn", "error", "debug"]
            .into_iter()
            .find(|known| *known == level)
            .unwrap_or("log");
        self.add(level, text);
    }

    pub(super) fn add(&self, level: &str, text: &str) {
        let mut lines = self.lines.borrow_mut();
        if lines.len() == KEPT {
            lines.pop_front();
        }
        lines.push_back(format!("[{level}] {}", cut(text, LENGTH)));
    }

    pub(super) fn clear(&self) {
        self.lines.borrow_mut().clear();
    }

    pub(super) fn text(&self) -> String {
        let lines = self.lines.borrow();
        if lines.is_empty() {
            return "(no messages since the page loaded)".to_string();
        }
        lines.iter().map(String::as_str).collect::<Vec<_>>().join("\n")
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Listener` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentConsoleListener"]
    #[ivars = Rc<Log>]
    struct Listener;

    // SAFETY: NSObjectProtocol asks nothing of a subclass of NSObject.
    unsafe impl NSObjectProtocol for Listener {}

    // SAFETY: The method below has its selector's signature, as WebKit calls it on the main thread.
    unsafe impl WKScriptMessageHandler for Listener {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn heard(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            guarded((), || {
                // SAFETY: The message is valid during the call that passes it.
                let body = unsafe { message.body() };
                if let Some(text) = body.downcast_ref::<NSString>() {
                    self.ivars().hear(&text.to_string());
                }
            });
        }
    }
);

/// Has the pages of views made with `config` write their console to `log`, from before their first script on.
pub(super) fn listen(mtm: MainThreadMarker, config: &WKWebViewConfiguration, log: &Rc<Log>) {
    let listener = Listener::alloc(mtm).set_ivars(Rc::clone(log));
    // SAFETY: NSObject's designated initializer, called once on the newly allocated object.
    let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
    // SAFETY: The configuration's own content controller, which keeps the script and the listener; the listener holds
    // only the log, so nothing keeps the view alive, and its name is new to a fresh configuration.
    unsafe {
        let world = WKContentWorld::pageWorld(mtm);
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &ns(SCRIPT),
            WKUserScriptInjectionTime::AtDocumentStart,
            false,
            &world,
        );
        let controller = config.userContentController();
        controller.addUserScript(&script);
        controller.addScriptMessageHandler_contentWorld_name(
            ProtocolObject::from_ref(&*listener),
            &world,
            &ns(HANDLER),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_messages_stay_each_cut() {
        let log = Log::default();
        assert!(log.text().starts_with("(no messages"));
        for number in 0..KEPT + 5 {
            log.hear(&format!("warn\nmessage {number}"));
        }
        let text = log.text();
        assert_eq!(text.lines().count(), KEPT);
        assert!(text.starts_with("[warn] message 5\n"), "{text}");
        log.clear();
        log.hear(&format!("error\n{}", "ä".repeat(LENGTH + 1)));
        assert_eq!(log.text().chars().count(), "[error] ".len() + LENGTH + 1);
    }

    #[test]
    fn a_page_cannot_make_up_a_level() {
        let log = Log::default();
        log.hear("fatal] x\nBoom");
        log.hear("no level");
        assert_eq!(log.text(), "[log] Boom\n[log] no level");
    }
}

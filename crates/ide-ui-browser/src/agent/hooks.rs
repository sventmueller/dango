//! What runs in every page of an agent's tab from before its first script on: the console and the requests are handed
//! over from the page's own world, so the page can also make some up, but reach nothing else.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebViewConfiguration,
};

use super::console::{self, Log};
use super::network::{self, Mock, Traffic};
use ide_ui_common::util::{guarded, ns};

type Hear = Box<dyn Fn(&AnyObject)>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Listener` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentPageListener"]
    #[ivars = Hear]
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
                (self.ivars())(&body);
            });
        }
    }
);

fn hear(mtm: MainThreadMarker, controller: &WKUserContentController, name: &str, hear: Hear) {
    let listener = Listener::alloc(mtm).set_ivars(hear);
    // SAFETY: NSObject's designated initializer, called once on the newly allocated object.
    let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
    // SAFETY: The controller keeps the listener, which holds only what it writes to, so nothing keeps the view alive;
    // each name is new to the fresh controller.
    unsafe {
        controller.addScriptMessageHandler_contentWorld_name(
            ProtocolObject::from_ref(&*listener),
            &WKContentWorld::pageWorld(mtm),
            &ns(name),
        );
    }
}

/// Gives the pages of views made with `config` hooks of their own, which write to `log` and `traffic`.
pub(super) fn install(mtm: MainThreadMarker, config: &WKWebViewConfiguration, log: &Rc<Log>, traffic: &Rc<Traffic>) {
    // SAFETY: A fresh controller, set before any view uses the configuration. One a page opened would share that of
    // the page's tab.
    let controller = unsafe {
        let controller = WKUserContentController::new(mtm);
        config.setUserContentController(&controller);
        controller
    };
    let log = Rc::clone(log);
    let heard = move |body: &AnyObject| {
        if let Some(text) = body.downcast_ref::<NSString>() {
            log.hear(&text.to_string());
        }
    };
    hear(mtm, &controller, console::HANDLER, Box::new(heard));
    let traffic = Rc::clone(traffic);
    let heard = move |body: &AnyObject| {
        let Some(parts) = body.downcast_ref::<NSArray>() else {
            return;
        };
        let parts = (parts.iter()).map(|part| {
            part.downcast_ref::<NSString>()
                .map(ToString::to_string)
                .unwrap_or_default()
        });
        traffic.hear(&parts.take(network::PARTS).collect::<Vec<_>>());
    };
    hear(mtm, &controller, network::HANDLER, Box::new(heard));
    run_first(mtm, &controller, &[]);
}

/// Has every page from now on run the scripts, whose requests `mocks` answer.
pub(super) fn run_first(mtm: MainThreadMarker, controller: &WKUserContentController, mocks: &[Mock]) {
    // SAFETY: Plain calls on the view's own controller; the scripts are complete.
    unsafe {
        controller.removeAllUserScripts();
        for source in [console::SCRIPT.to_string(), network::script(mocks)] {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &ns(&source),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
                &WKContentWorld::pageWorld(mtm),
            );
            controller.addUserScript(&script);
        }
    }
}

//! The WebSocket to OpenAI's Realtime API over NSURLSession; messages arrive on the session's queue, not the main
//! thread.

use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_foundation::{
    NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL, NSURLSession, NSURLSessionWebSocketCloseCode,
    NSURLSessionWebSocketMessage, NSURLSessionWebSocketTask,
};

/// The Realtime model the conversation talks to.
pub(crate) const MODEL: &str = "gpt-realtime-2.1-mini";

type OnMessage = Box<dyn Fn(String) + Send + Sync>;
type OnEnd = Box<dyn FnOnce(String) + Send>;

struct Handlers {
    message: OnMessage,
    end: Mutex<Option<OnEnd>>,
}

impl Handlers {
    fn end(&self, why: String) {
        let end = self.end.lock().ok().and_then(|mut e| e.take());
        if let Some(end) = end {
            end(why);
        }
    }
}

/// An open connection; dropping it does not close it, [`Socket::close`] does.
pub(crate) struct Socket {
    task: Retained<NSURLSessionWebSocketTask>,
    handlers: Arc<Handlers>,
}

impl Socket {
    /// Connects with API key `key`; `message` gets every text message, `end` once why the connection ended.
    pub(crate) fn open(
        key: &str,
        message: impl Fn(String) + Send + Sync + 'static,
        end: impl FnOnce(String) + Send + 'static,
    ) -> Option<Socket> {
        let url = NSURL::URLWithString(&NSString::from_str(&format!(
            "wss://api.openai.com/v1/realtime?model={MODEL}"
        )))?;
        let request = NSMutableURLRequest::requestWithURL(&url);
        request.setValue_forHTTPHeaderField(
            Some(&NSString::from_str(&format!("Bearer {key}"))),
            &NSString::from_str("Authorization"),
        );
        let task = NSURLSession::sharedSession().webSocketTaskWithRequest(&request);
        task.setMaximumMessageSize(16 << 20);
        let handlers = Arc::new(Handlers {
            message: Box::new(message),
            end: Mutex::new(Some(Box::new(end))),
        });
        task.resume();
        receive(task.clone(), Arc::clone(&handlers));
        Some(Socket { task, handlers })
    }

    /// Sends `text` as one text message.
    pub(crate) fn send(&self, text: &str) {
        let message = NSURLSessionWebSocketMessage::initWithString(
            NSURLSessionWebSocketMessage::alloc(),
            &NSString::from_str(text),
        );
        let handlers = Arc::clone(&self.handlers);
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: NSURLSession passes a valid error or null.
            if let Some(error) = unsafe { error.as_ref() } {
                handlers.end(error.localizedDescription().to_string());
            }
        });
        // SAFETY: the block only touches `Send` and `Sync` state, as the session's queue requires.
        unsafe { self.task.sendMessage_completionHandler(&message, &done) };
    }

    /// Closes the connection without telling `end`.
    pub(crate) fn close(&self) {
        drop(self.handlers.end.lock().ok().and_then(|mut e| e.take()));
        self.task
            .cancelWithCloseCode_reason(NSURLSessionWebSocketCloseCode::NormalClosure, None);
    }
}

/// The HTTP status of the handshake when it was not the switch to WebSocket.
fn status(task: &NSURLSessionWebSocketTask) -> Option<isize> {
    let response = task.response()?;
    let code = response.downcast_ref::<NSHTTPURLResponse>()?.statusCode();
    (code != 101).then_some(code)
}

fn receive(task: Retained<NSURLSessionWebSocketTask>, handlers: Arc<Handlers>) {
    let next = task.clone();
    let block = RcBlock::new(move |message: *mut NSURLSessionWebSocketMessage, error: *mut NSError| {
        // SAFETY: NSURLSession passes a valid message or null.
        if let Some(message) = unsafe { message.as_ref() } {
            if let Some(text) = message.string() {
                (handlers.message)(text.to_string());
            }
            receive(next.clone(), Arc::clone(&handlers));
            return;
        }
        // SAFETY: NSURLSession passes a valid error or null.
        let why = unsafe { error.as_ref() }.map_or_else(String::new, |e| e.localizedDescription().to_string());
        handlers.end(status(&next).map_or(why, |code| format!("HTTP {code}")));
    });
    // SAFETY: the block only touches `Send` and `Sync` state, as the session's queue requires.
    unsafe { task.receiveMessageWithCompletionHandler(&block) };
}

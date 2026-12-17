//! The heartbeat of the app's connections to servers (E434): every little while, and at once after the Mac woke up,
//! each connection is asked whether its server still answers; one that does not is let go and built again, the tabs
//! on its sessions showing that meanwhile. A server that stays away is looked for again with a growing pause (E425).

use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Duration;

use block2::RcBlock;
use ide_server::Client;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidWakeNotification};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSOperationQueue};

use crate::context::AppContext;

/// How often a connection is asked whether its server answers.
const BEAT: Duration = Duration::from_secs(20);
/// How long the server may take for that.
const WAIT: Duration = Duration::from_secs(5);
/// The first pause before a lost server is looked for again, and the longest.
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);

/// The pauses between the attempts to reach a server again: doubling from a second up to a minute.
#[derive(Debug, Default)]
pub(super) struct Backoff {
    attempts: u32,
}

impl Backoff {
    /// The pause before the next attempt.
    pub(super) fn next(&mut self) -> Duration {
        let pause = FIRST
            .checked_mul(1 << self.attempts.min(16))
            .map_or(LONGEST, |pause| pause.min(LONGEST));
        self.attempts = self.attempts.saturating_add(1);
        pause
    }
}

/// The observer of the Mac's wake, which the app keeps for as long as it runs.
#[derive(Default)]
pub(crate) struct Watch(std::cell::RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(observer) = self.0.borrow_mut().take() {
            let center = NSWorkspace::sharedWorkspace().notificationCenter();
            // SAFETY: The token came from this center's block-based `addObserverForName` and is removed only here.
            unsafe { center.removeObserver(observer.as_ref()) };
        }
    }
}

/// Starts the heartbeat and the check after each wake, once, as the app launches.
pub(crate) fn watch(cx: &AppContext) {
    let watch = &cx.server_agents().health;
    if watch.0.borrow().is_some() {
        return;
    }
    let back = cx.back();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        ide_core::main_thread::guarded((), || {
            back.with(|cx| check(cx));
        });
    });
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: The name is the framework's own constant, which lives as long as the process.
    let name = unsafe { NSWorkspaceDidWakeNotification };
    // SAFETY: The main queue runs the block on the main thread, where what it captures lives, and the token is removed
    // when the watch drops.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    };
    *watch.0.borrow_mut() = Some(token);
    beat(cx);
}

/// Checks every connection now and again after the next beat.
fn beat(cx: &AppContext) {
    check(cx);
    let back = cx.back();
    ide_core::main_thread::main_after(BEAT, move || {
        back.with(|cx| beat(cx));
    });
}

/// Asks the app's server and every remote machine's whether they still answer, looks for the app's server again where
/// tabs wait for it, and asks after the prompts and the handles' changes whose outcome stayed unclear (E424).
fn check(cx: &AppContext) {
    match cx.server().client() {
        Some(client) => {
            let back = cx.back();
            ask(client, move |client, answered| {
                back.with(|cx| {
                    let current = cx.server().client().is_some_and(|now| Arc::ptr_eq(&now, &client));
                    if !answered && current {
                        ide_core::diag::report("server", "the server stopped answering");
                        crate::server_link::dropped(cx);
                    }
                });
            });
        }
        None if super::waits_for_server(cx) => crate::server_link::retry(cx),
        None => {}
    }
    super::remote::check(cx);
    ide_ui_agent::retry_unclear(cx.agent());
    super::Served::new(cx).ask_after_unclear();
}

/// Asks `client`'s server whether it answers, off the main thread; `then` hears it on the main thread.
pub(super) fn ask(client: Arc<Client>, then: impl FnOnce(Arc<Client>, bool) + 'static) {
    let then = super::on_main(move |(client, answered)| then(client, answered));
    crate::server_link::off_main(move || {
        let answered = answers(&client);
        then((client, answered));
    });
}

/// Whether `client`'s server answers in time; a refusal is an answer too.
fn answers(client: &Client) -> bool {
    use ide_server::AskError;
    !matches!(
        client.ping(WAIT),
        Err(AskError::Expired | AskError::Closed | AskError::NotSent)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pause_doubles_from_a_second_up_to_a_minute() {
        let mut backoff = Backoff::default();
        let pauses: Vec<u64> = (0..9).map(|_| backoff.next().as_secs()).collect();
        assert_eq!(pauses, vec![1, 2, 4, 8, 16, 32, 60, 60, 60]);
        for _ in 0..100 {
            backoff.next();
        }
        assert_eq!(backoff.next(), LONGEST, "no overflow after many attempts");
    }

    #[test]
    fn a_server_that_answers_is_alive() {
        let (_dir, _hub, client) = crate::server_agents::tests::served("health-alive");
        assert!(answers(&client));
    }
}

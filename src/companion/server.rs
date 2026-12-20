//! The iPhone link while the app's server runs it (docs/phase-22.md, stage 5): the app reports its windows to the
//! server and carries out what the server hands on.

use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_companion::wire::{PhoneCall, PhoneEvent, WindowCall, WindowEvent};
use ide_companion::{Forwarded, Report, to_json};
use ide_server::{AskError, Client, Question};
use ide_ui_companion::Reporter;
use ide_wire::capability::{PHONE, WINDOW};
use ide_wire::{Content, Event};

use crate::context::AppContext;

/// How long the server may take to answer a report or to say whether it runs the bridge.
const ASK: Duration = Duration::from_secs(2);

/// How long after a report that did not arrive the next one goes.
const AGAIN: Duration = Duration::from_secs(10);

/// The server connected: the windows go to it from now on, and once it says whether its bridge runs, this app writes to
/// iCloud or stops.
pub(crate) fn connected(cx: &AppContext) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let name = objc2::rc::autoreleasepool(|_| ide_ui_companion::computer_name()).unwrap_or_else(|| "Mac".to_owned());
    super::grant::local(cx, &client, name);
    let (back, reached) = (cx.back(), Arc::clone(&client));
    let reporter: Reporter = Rc::new(move |report: Report| {
        back.with(|cx| crate::server_tabs::follow(cx));
        let client = Arc::clone(&client);
        crate::server_link::off_main(move || reported(&client, &report));
    });
    ide_ui_companion::serve_through(cx.companion(), reporter);
    ask_bridge(cx, reached);
}

/// Asks the server at `client` whether its bridge runs, and again every [`AGAIN`] until it says so, as long as it is the
/// one the app is connected to.
fn ask_bridge(cx: &AppContext, client: Arc<Client>) {
    let back = cx.back();
    crate::server_link::off_main(move || {
        let answer = bridge_of(&client);
        let asked = Arc::downgrade(&client);
        drop(client);
        ide_core::main_thread::main_soon(move || {
            back.with(|cx| {
                if current(cx, &asked).is_none() {
                    return;
                }
                match answer {
                    Ok(prefix) => ide_ui_companion::bridge_answered(cx.companion(), prefix.is_some()),
                    Err(why) => {
                        ide_core::diag::report("server", format!("whether it writes to iCloud stays unknown: {why}"));
                        ask_bridge_later(cx, asked);
                    }
                }
            });
        });
    });
}

fn ask_bridge_later(cx: &AppContext, asked: Weak<Client>) {
    let back = cx.back();
    ide_core::main_thread::main_after(AGAIN, move || {
        back.with(|cx| {
            if let Some(client) = current(cx, &asked) {
                ask_bridge(cx, client);
            }
        });
    });
}

/// The client `asked`, if the app is still connected through it.
fn current(cx: &AppContext, asked: &Weak<Client>) -> Option<Arc<Client>> {
    (cx.server().client()).filter(|client| std::ptr::eq(Arc::as_ptr(client), asked.as_ptr()))
}

/// The server went away: this app writes to iCloud itself again, if the link is on, once the server stayed away
/// longer than a restart takes (F13).
pub(crate) fn disconnected(cx: &AppContext) {
    ide_ui_companion::server_gone(cx.companion());
}

/// The prefix of the ids under which the server `client` reaches writes to iCloud, `None` while it does not, as one
/// that does not know the question; an error when it did not say. Blocks.
pub(super) fn bridge_of(client: &Client) -> Result<Option<String>, AskError> {
    prefix_in(client.addon(PHONE, &PhoneCall::Bridge, ASK))
}

fn prefix_in(answer: Result<Option<Content>, AskError>) -> Result<Option<String>, AskError> {
    match answer {
        Ok(Some(prefix)) => prefix
            .read::<Option<String>>()
            .map_err(|error| AskError::Unreadable(error.to_string())),
        Ok(None) | Err(AskError::Unsupported(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Handles `event` if it is the iPhone's or about the windows, and says whether it was.
pub(crate) fn heard(cx: &AppContext, event: Option<&Event>) -> bool {
    let Some(Event::Addon { addon, event }) = event else {
        return false;
    };
    match addon.as_str() {
        PHONE => {
            if let Ok(PhoneEvent::Bridge { on }) = event.read() {
                ide_ui_companion::bridge(cx.companion(), on);
                super::grant::look(cx);
            }
            true
        }
        WINDOW => {
            if let Ok(WindowEvent::ReportAgain) = event.read() {
                ide_ui_companion::report_now(cx.companion());
            }
            true
        }
        _ => false,
    }
}

/// Carries out what the server asks for the iPhone with `question`; what this build cannot read it refuses.
pub(crate) fn asked(cx: &AppContext, question: Question) {
    let Some(client) = cx.server().client() else {
        return;
    };
    let (action, command) = match question.call.read() {
        Ok(PhoneEvent::Carry { action, command }) => (to_json(&action), command),
        _ => (String::new(), None),
    };
    ide_ui_companion::carry_out_forwarded(cx.companion(), &action, command, move |forwarded: Forwarded| {
        crate::server_link::off_main(move || {
            client.answer(&question, Content::of(&forwarded).ok());
        });
    });
}

/// Sends `report`; unanswered it goes again.
fn reported(client: &Client, report: &Report) {
    if let Err(AskError::Expired) = client.addon(WINDOW, &WindowCall::Report(report.clone()), ASK) {
        ide_core::diag::report("server", "the report of the windows went unanswered");
        ide_core::main_thread::main_after(AGAIN, ide_ui_companion::changed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addon<T: serde::Serialize + ?Sized>(addon: &str, event: &T) -> Event {
        Event::Addon {
            addon: addon.to_owned(),
            event: Content::of(event).unwrap(),
        }
    }

    fn report_again() -> Event {
        addon(WINDOW, &WindowEvent::ReportAgain)
    }

    #[test]
    fn only_the_iphones_events_are_heard_here() {
        let cx = AppContext::default();
        assert!(!heard(&cx, None), "a lost connection is the link's");
        assert!(!heard(&cx, Some(&Event::Ending)));
        assert!(heard(&cx, Some(&report_again())));
        let bridge = addon(PHONE, &PhoneEvent::Bridge { on: true });
        assert!(heard(&cx, Some(&bridge)));
        assert!(heard(&cx, Some(&addon(PHONE, "holographic"))), "nothing to do");
        assert!(!heard(&cx, Some(&addon("holograms", "on"))), "another add-on's");
    }

    #[test]
    fn a_server_that_did_not_say_is_not_one_without_a_bridge() {
        let said = |prefix: Option<&str>| Ok(Some(Content::of(&prefix).unwrap()));
        assert_eq!(prefix_in(said(Some("abc.0"))).unwrap().as_deref(), Some("abc.0"));
        assert!(matches!(prefix_in(said(None)), Ok(None)));
        let unknown = ide_wire::Refusal::of(ide_wire::refusal::UNKNOWN);
        assert!(matches!(prefix_in(Err(AskError::Unsupported(unknown))), Ok(None)));
        for error in [AskError::Expired, AskError::Closed, AskError::NotSent] {
            assert!(prefix_in(Err(error)).is_err());
        }
        assert!(prefix_in(Ok(Some(Content::of(&7).unwrap()))).is_err());
    }

    #[test]
    fn without_a_server_the_windows_go_nowhere() {
        let cx = AppContext::default();
        connected(&cx);
        disconnected(&cx);
        // A reporter would read the windows through the workspace host, which no test installs.
        assert!(heard(&cx, Some(&report_again())));
    }
}

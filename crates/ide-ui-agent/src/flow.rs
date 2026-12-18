//! How an agent tab moves its prompts through its session, without AppKit (E98): handing one over and taking in the
//! reply, asking after one whose outcome stayed unclear (E424), settling one by where its turn stands (E427), and
//! losing the session to a server that no longer runs it (F1). The tab in the window and the headless tab of the
//! tests run this same code through [`Shell`].

use std::cell::RefCell;
use std::rc::Rc;

use ide_core::explain::Explained;
use ide_session::{Delivery, Prompt, Signal, TurnId};
use ide_thread::UserMessage;

use crate::checkpoint::Checkpoint;
use crate::driven::Driven;
use crate::model::State;
use crate::model::outbox::Buffer;
use crate::source::Source;
use crate::{Link, Unsent};

/// The way back to a tab from an answer that comes later, which finds it only while it is open.
pub(crate) type Back<S> = Box<dyn Fn() -> Option<Rc<S>>>;

/// What a tab does around its state that the flow leaves to it.
pub(crate) trait Shell: 'static {
    fn state(&self) -> &RefCell<State>;
    fn back(&self) -> Back<Self>;
    /// Whether the agent gives prompts no id of its own, so the app's own names a prompt.
    fn app_ids(&self) -> bool;
    /// Writes the outbox where its prompts changed (E429).
    fn save_outbox(&self);
    fn refresh_composer(&self);
    /// Puts a message that did not go out back into the composer.
    fn give_back(&self, message: &UserMessage);
    /// Takes the waiting entry of `message`, which did not go out, off the timeline.
    fn not_sent(&self, message: &UserMessage);
    /// A turn began, which the review of the checkpoints follows.
    fn turn_started(&self);
    fn notice(&self, text: &str);
    fn show_link(&self);
    fn refresh(&self);
    /// The server no longer runs the tab's session (F1).
    fn lost(&self);
    fn send_queued(&self);
}

/// The id a prompt carries before it goes out, under which a server runs it at most once (E424).
pub(crate) fn command_id() -> String {
    format!("prompt-{}", ide_thread::ThreadId::new())
}

/// Where a message the user sends goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    /// Straight to the session: one the tab follows, or into the turn that runs where its agent takes it there.
    Deliver,
    /// Into the tab's queue while a turn runs or the session is not there yet.
    Queue,
    /// To the tab's own session now.
    Send,
}

/// Where `state`'s tab sends a message now.
pub(crate) fn route(state: &State) -> Route {
    if state.source().driven().is_some() {
        return Route::Deliver;
    }
    let source = state.source();
    let joins = source.is_live() && source.handle().is_some_and(|handle| handle.kind().joins_turn());
    if crate::compose::reaches_turn(state.status(), state.is_sending(), joins, !state.queue().is_empty()) {
        return Route::Deliver;
    }
    if state.running() || !state.source().is_live() {
        return Route::Queue;
    }
    Route::Send
}

/// Sends `message` straight to the session, which takes it into its queue or the turn that runs.
pub(crate) fn deliver<S: Shell>(tab: &S, mut message: UserMessage) {
    let app_ids = tab.app_ids();
    if app_ids && message.message_id.is_none() {
        message.message_id = Some(format!("app-{}", ide_thread::ThreadId::new()));
    }
    let own_id = message.message_id.clone().filter(|_| app_ids);
    let once = command_id();
    {
        let mut state = tab.state().borrow_mut();
        state.delivering(&message);
        state.outbox_sending(&message, Some(once.clone()), Vec::new());
    }
    tab.save_outbox();
    let sender = tab.state().borrow().source().sender();
    let Some(sender) = sender else {
        tab.state().borrow_mut().outbox_settled(&message);
        return delivered(tab, &message, Err(ide_session::words::gone().into()), None);
    };
    let (back, sent_message, once_kept) = (tab.back(), message.clone(), sender.runs_once());
    sender.send_then(message, Some(once), move |sent| {
        let Some(tab) = back() else { return };
        outbox_after(&*tab, &sent_message, &sent);
        if !kept_unclear(&*tab, &sent_message, &sent, once_kept) {
            delivered(&*tab, &sent_message, sent.map(|uuid| uuid.or(own_id)), None);
        }
    });
}

/// Hands `prompt` to the tab's own session `driven` under a new id, kept in the outbox before it goes out (E424,
/// E429); the session's answer says the turn it begins, that it went out, or why not.
pub(crate) fn hand_over<S: Shell>(tab: &S, driven: &Driven, prompt: Prompt) {
    let message = prompt.message.clone();
    let once = command_id();
    #[cfg(feature = "checkpoints")]
    let buffers = Buffer::of(&prompt.buffers);
    #[cfg(not(feature = "checkpoints"))]
    let buffers = Buffer::of(&[]);
    (tab.state().borrow_mut()).outbox_sending(&message, Some(once.clone()), buffers);
    tab.save_outbox();
    let (back, once_kept) = (tab.back(), driven.runs_once());
    driven.prompt_then(prompt, Some(once), move |handed| {
        let Some(tab) = back() else { return };
        let tab = &*tab;
        outbox_after(tab, &message, &handed);
        if kept_unclear(tab, &message, &handed, once_kept) {
            tab.state().borrow_mut().delivering(&message);
            return tab.refresh_composer();
        }
        match handed {
            Ok(Some(turn)) => tab.state().borrow_mut().handed_over(turn, message),
            Ok(None) => {
                tab.state().borrow_mut().delivering(&message);
                delivered(tab, &message, Ok(None), None);
            }
            Err(error) => {
                tab.not_sent(&message);
                tab.state().borrow_mut().delivering(&message);
                delivered(tab, &message, Err(error), None);
            }
        }
    });
}

/// Whether `sent` left open whether the message went out while its server runs an id at most once (E424): it then
/// stays in the outbox, asked after under the same id once the server answers again, instead of going back to the
/// composer; whoever sent it from outside the tab hears that it is unclear.
pub(crate) fn kept_unclear<S: Shell, T>(
    tab: &S,
    message: &UserMessage,
    sent: &Result<T, Unsent>,
    runs_once: bool,
) -> bool {
    let Err(unclear @ Unsent::Unclear(why)) = sent else {
        return false;
    };
    if !runs_once {
        return false;
    }
    ide_core::diag::report("sending to the agent, asked after later", why);
    let owed = tab.state().borrow_mut().commands_mut().settle(message);
    if let Some(owed) = owed {
        owed.pay(Err(unclear.clone()));
    }
    true
}

/// Settles `message` in the outbox as `sent` says: it leaves once it went out or was refused, and stays while it is
/// unclear whether it did (E424, E429).
fn outbox_after<S: Shell, T>(tab: &S, message: &UserMessage, sent: &Result<T, Unsent>) {
    let mut state = tab.state().borrow_mut();
    match sent {
        Err(Unsent::Unclear(_)) => state.outbox_unclear(message),
        _ => state.outbox_settled(message),
    }
}

/// Takes in that `message` went out, or did not: then its text and attachments go back to the composer, beside what
/// the user typed since (E429), unless the iPhone that sent it hears why.
pub(crate) fn delivered<S: Shell>(
    tab: &S,
    message: &UserMessage,
    sent: Result<Option<String>, Unsent>,
    checkpoint: Option<Checkpoint>,
) {
    match sent {
        Ok(id) => {
            let owed = {
                let mut state = tab.state().borrow_mut();
                state.sent(id, checkpoint);
                state.commands_mut().settle(message)
            };
            if let Some(owed) = owed {
                owed.pay(Ok(()));
            }
            tab.turn_started();
        }
        Err(error) => {
            ide_core::diag::report("sending to the agent", error.why());
            let owed = tab.state().borrow_mut().commands_mut().failed(message);
            match owed {
                Some(owed) => owed.pay(Err(error)),
                None => tab.give_back(message),
            }
        }
    }
    tab.refresh_composer();
}

/// Sends again, under the same id, each prompt whose outcome stayed unclear, where the server runs an id at most
/// once (E424, E426): one the session took is settled by where it stands now, since its turn may be over (F3); one
/// the server owns already leaves the outbox; one the session refused gives its text back. One the server says it
/// will never know about, or that waited longer than the server remembers ids, goes back to the composer with a
/// notice, for the user to send it again or let it go (F12).
pub(crate) fn resend_unclear<S: Shell>(tab: &S) {
    let own = tab.state().borrow().source().tab_session().cloned();
    let Some(own) = own.filter(Driven::runs_once) else {
        return;
    };
    let unclear = tab.state().borrow().outbox_unclear_list();
    for pending in unclear {
        let Some(once) = pending.command.clone() else { continue };
        if pending.is_stale() {
            unknowable(tab, &pending.message);
            continue;
        }
        let (back, message) = (tab.back(), pending.message);
        let buffers = Buffer::contents(&pending.buffers);
        own.prompt_again(message.clone(), buffers, once, move |handed| {
            let Some(tab) = back() else { return };
            resent(&*tab, &message, handed);
        });
    }
}

/// Takes in what came of sending `message` again under its id.
fn resent<S: Shell>(tab: &S, message: &UserMessage, handed: Result<Option<TurnId>, Unsent>) {
    // Another ask of the same id may have settled it already.
    let open = (tab.state().borrow().outbox_unclear_list().iter())
        .any(|pending| crate::model::outbox::same(&pending.message, message));
    if !open {
        return;
    }
    match handed {
        Err(Unsent::Unclear(_)) => {}
        Err(Unsent::Unknowable(_)) => unknowable(tab, message),
        Ok(Some(turn)) => {
            {
                let mut state = tab.state().borrow_mut();
                state.outbox_settled(message);
                state.handed_over(turn, message.clone());
            }
            ask_delivery(tab);
        }
        Ok(None) => {
            tab.state().borrow_mut().outbox_settled(message);
            tab.state().borrow_mut().delivering(message);
            delivered(tab, message, Ok(None), None);
        }
        Err(refused) => {
            tab.state().borrow_mut().outbox_settled(message);
            delivered(tab, message, Err(refused), None);
        }
    }
    tab.save_outbox();
}

/// Whether the prompt handed out as `message` went out will stay unclear: it leaves the outbox and goes back to the
/// composer with a notice, so it is asked after no more and the user decides (F12).
fn unknowable<S: Shell>(tab: &S, message: &UserMessage) {
    tab.state().borrow_mut().outbox_settled(message);
    let why = splat_i18n::t("Ob die Nachricht ankam, bleibt unklar.");
    tab.notice(why);
    delivered(tab, message, Err(Unsent::Unknowable(Explained(why.to_owned()))), None);
}

/// Asks the session where the message it holds for the tab stands, which settles it without the signal that went
/// out with it (E427): it went out, the session refused or dropped it, or it still waits. A turn a server that runs
/// prompts once no longer knows was its own to keep, so it counts as gone out (C2).
pub(crate) fn ask_delivery<S: Shell>(tab: &S) {
    let own = tab.state().borrow().source().tab_session().cloned();
    let (Some(own), Some(turn)) = (own, tab.state().borrow().handed_turn()) else {
        return;
    };
    let (back, kept_there) = (tab.back(), own.runs_once());
    own.delivery_then(turn, move |delivery| {
        let Some(tab) = back() else { return };
        if let Some(sent) = delivery.and_then(|delivery| settled_by(delivery, kept_there)) {
            went_out(&*tab, turn, sent, None);
        }
    });
}

/// What `delivery` of a prompt the tab handed over settles: it went out, or did not; `None` while it waits. A turn a
/// server that runs prompts once does not know, as one from before it started again, was its own to keep (C2, F3).
pub(crate) fn settled_by(delivery: Delivery, kept_there: bool) -> Option<Result<Option<String>, Explained>> {
    match delivery {
        Delivery::Sent(id) => Some(Ok(id)),
        Delivery::Unknown if kept_there => Some(Ok(None)),
        Delivery::Refused(why) => Some(Err(Explained(why))),
        Delivery::Cancelled | Delivery::Unknown => Some(Err(crate::driven::gone())),
        Delivery::Waiting => None,
    }
}

/// The message the driver took for `turn` went out with `checkpoint` taken before it, or did not: the agent refused
/// it, or the turn or the session ended before it went out. A message that went out before is left alone. A message
/// of an agent that gives prompts no id keeps the app's own, which the checkpoint is kept under (I6).
pub(crate) fn went_out<S: Shell>(
    tab: &S,
    turn: TurnId,
    sent: Result<Option<String>, Explained>,
    checkpoint: Option<Checkpoint>,
) {
    let Some(message) = tab.state().borrow_mut().take_handed(turn) else {
        return;
    };
    let app_id = message.message_id.clone().filter(|_| tab.app_ids());
    if sent.is_err() {
        tab.not_sent(&message);
    }
    tab.state().borrow_mut().delivering(&message);
    let sent = sent.map(|id| id.or(app_id)).map_err(Unsent::from);
    delivered(tab, &message, sent, checkpoint);
}

/// Takes in what `signal` of the tab's own session says of the message its driver took: that it went out, or that
/// its turn or the session ended first. Any other signal comes back, as does the session's end, which says more.
pub(crate) fn heard<S: Shell>(tab: &S, signal: Signal) -> Option<Signal> {
    match signal {
        #[cfg(feature = "checkpoints")]
        Signal::Delivered { turn, sent, checkpoint } => went_out(tab, turn, sent, checkpoint),
        #[cfg(not(feature = "checkpoints"))]
        Signal::Delivered { turn, sent, .. } => went_out(tab, turn, sent, None),
        Signal::TurnEnded(end) => went_out(tab, end.turn, Err(crate::driven::gone()), None),
        ended @ Signal::Ended { .. } => {
            let handed = tab.state().borrow().handed_turn();
            if let Some(turn) = handed {
                went_out(tab, turn, Err(crate::driven::gone()), None);
            }
            return Some(ended);
        }
        other => return Some(other),
    }
    None
}

/// Shows the tab how its registry reaches its session now (E425, E426, E434): one the server lost starts again (F1);
/// once it reaches it again, the tab asks where its handed prompt stands and sends what waited.
pub(crate) fn link_changed<S: Shell>(tab: &S) {
    tab.show_link();
    let missing = (tab.state().borrow().source().tab_session()).is_some_and(|own| own.link() == Link::Missing);
    if missing {
        return tab.lost();
    }
    tab.refresh();
    let (reaches, ready) = {
        let state = tab.state().borrow();
        let reaches = state.source().link().reaches();
        (reaches, reaches && state.source().is_live() && !state.running())
    };
    if reaches {
        ask_delivery(tab);
    }
    if ready {
        resend_unclear(tab);
        tab.send_queued();
    }
}

/// The server no longer runs the tab's session `own`, as after it started again (F1): the session ends in the tab;
/// a prompt the server took is its own, which it keeps over its restart and sends in the session it starts again
/// (C2), so it does not go back to the queue to go out twice. Whether prompts wait or one's outcome is unclear, so the
/// tab starts again at once.
pub(crate) fn lose<S: Shell>(tab: &S, own: &Driven) -> bool {
    let handed = own
        .runs_once()
        .then(|| {
            let mut state = tab.state().borrow_mut();
            let turn = state.handed_turn()?;
            state.take_handed(turn)
        })
        .flatten();
    if let Some(message) = handed {
        tab.state().borrow_mut().delivering(&message);
        delivered(tab, &message, Ok(None), None);
    }
    let source = tab.state().borrow_mut().end();
    source.end();
    let state = tab.state().borrow();
    !state.queue().is_empty() || !state.outbox_unclear_list().is_empty()
}

/// Whether a tab that lost its session starts it again at once: where prompts wait or one's outcome is unclear, or
/// where the user looks at it; else it waits for that (F1).
pub(crate) fn starts_now(waiting: bool, shown: bool) -> bool {
    waiting || shown
}

/// Runs `driven`, the tab's own session the registry started; one a start that overtook this one began ends. The
/// prompts whose outcome stayed unclear are asked after in it under their ids, as after the server that ran the
/// session before started again (F1).
pub(crate) fn run<S: Shell>(tab: &S, driven: Driven) {
    let replaced = tab.state().borrow_mut().started(Source::Session(driven));
    replaced.end();
    resend_unclear(tab);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_asked_after_is_settled_by_where_its_turn_stands() {
        assert_eq!(
            settled_by(Delivery::Sent(Some("m".into())), true),
            Some(Ok(Some("m".into())))
        );
        assert_eq!(settled_by(Delivery::Waiting, true), None, "it still waits");
        assert_eq!(
            settled_by(Delivery::Unknown, true),
            Some(Ok(None)),
            "a server that took it keeps it, so it does not come back to go out twice (F3, C2)"
        );
        assert!(matches!(settled_by(Delivery::Unknown, false), Some(Err(_))));
        assert!(matches!(settled_by(Delivery::Cancelled, true), Some(Err(_))));
    }

    #[test]
    fn a_tab_that_lost_its_session_starts_it_again_at_once_only_where_something_waits_or_it_shows() {
        assert!(
            starts_now(true, false),
            "a queued or unclear prompt goes out in the new session (F1)"
        );
        assert!(starts_now(false, true));
        assert!(
            !starts_now(false, false),
            "a hidden idle tab waits until it comes to the front"
        );
    }
}

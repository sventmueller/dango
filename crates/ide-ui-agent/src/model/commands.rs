//! The commands of the iPhone that sent the tab's messages, so the line of each message names its command (E409),
//! and the answer to the command whose message goes out while the iPhone waits for it (E408): once the session
//! said whether it went out, which a session in the server says later (E430).

use std::collections::VecDeque;

use ide_core::explain::Explained;

use crate::Unsent;

/// How many messages sent from the iPhone the tab keeps the command of.
const KEPT: usize = 64;

/// The answer owed to whoever sent one message from outside the tab; one let go unpaid, as with the tab, answers
/// that whether the message went out stayed unclear, so nobody waits for it for ever.
pub(crate) struct Owed(Option<Pay>);

type Pay = Box<dyn FnOnce(Result<(), Unsent>)>;

impl Owed {
    pub(crate) fn new(done: impl FnOnce(Result<(), Unsent>) + 'static) -> Owed {
        Owed(Some(Box::new(done)))
    }

    pub(crate) fn pay(mut self, result: Result<(), Unsent>) {
        if let Some(done) = self.0.take() {
            done(result);
        }
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done(Err(Unsent::Unclear(Explained(
                splat_i18n::t("Die Sitzung hat nicht rechtzeitig geantwortet.").to_owned(),
            ))));
        }
    }
}

/// What the tab keeps of a message sent from outside it.
#[derive(Default)]
struct Outside {
    /// The iPhone's command that sent it.
    command: Option<String>,
    owed: Option<Owed>,
}

/// Each message is followed by its place in the queue and then by the id it goes out under, as two may say the same.
#[derive(Default)]
pub(crate) struct Commands {
    /// The message on its way between its sender, the queue and the session, within one call.
    now: Option<Outside>,
    /// The messages in the tab's queue, with their places.
    queued: Vec<(usize, Outside)>,
    /// The place the message dispatched last took.
    joined: Option<usize>,
    /// The messages handed to the session, by the id they go out under.
    out: VecDeque<(String, Outside)>,
    /// The command of each message that went out, by the message's id in the thread.
    sent: VecDeque<(String, String)>,
}

impl Commands {
    /// The message dispatched next came from outside the tab, from the iPhone's `command` where it names one; `owed`
    /// is answered once the session said whether it went out.
    pub(crate) fn dispatching(&mut self, command: Option<&str>, owed: Owed) {
        self.joined = None;
        self.now = Some(Outside {
            command: command.map(str::to_owned),
            owed: Some(owed),
        });
    }

    /// The answer owed for the message just dispatched where that did not hand it to the session, as the tab queued it.
    pub(crate) fn dispatched(&mut self) -> Option<Owed> {
        if let Some(now) = self.now.take() {
            return now.owed;
        }
        let place = self.joined.take()?;
        (self.queued.iter_mut())
            .find(|(at, _)| *at == place)
            .and_then(|(_, outside)| outside.owed.take())
    }

    /// The message on its way joined the queue at `place`.
    pub(crate) fn joined(&mut self, place: usize) {
        if let Some(now) = self.now.take() {
            self.queued.push((place, now));
            self.joined = Some(place);
        }
    }

    /// `count` messages were put at the head of the queue.
    pub(crate) fn put_before(&mut self, count: usize) {
        for (place, _) in &mut self.queued {
            *place += count;
        }
    }

    /// The message at `place` left the queue, to go out now or for good.
    pub(crate) fn left(&mut self, place: usize) {
        let at = self.queued.iter().position(|(at, _)| *at == place);
        self.now = at.map(|at| self.queued.remove(at).1);
        for (at, _) in &mut self.queued {
            *at -= usize::from(*at > place);
        }
    }

    /// The message on its way is handed to the session under `once`.
    pub(crate) fn going(&mut self, once: &str) {
        if let Some(now) = self.now.take() {
            if self.out.len() == KEPT {
                self.out.pop_front();
            }
            self.out.push_back((once.to_owned(), now));
        }
    }

    /// The message handed over under `once` is back in the queue at `place`.
    pub(crate) fn back(&mut self, once: &str, place: usize) {
        if let Some(outside) = self.take(once) {
            self.queued.push((place, outside));
        }
    }

    fn take(&mut self, once: &str) -> Option<Outside> {
        let at = self.out.iter().position(|(out, _)| out == once)?;
        self.out.remove(at).map(|(_, outside)| outside)
    }

    /// The message handed over under `once` went out as `id`, the agent's or the app's own; the answer owed for it.
    pub(crate) fn sent(&mut self, once: &str, id: Option<&str>) -> Option<Owed> {
        let outside = self.take(once)?;
        if let (Some(id), Some(command)) = (id, outside.command) {
            if self.sent.len() == KEPT {
                self.sent.pop_front();
            }
            self.sent.push_back((id.to_owned(), command));
        }
        outside.owed
    }

    /// Whether the message handed over under `once` went out is unclear; the answer owed for it.
    pub(crate) fn unclear(&mut self, once: &str) -> Option<Owed> {
        let (_, outside) = self.out.iter_mut().find(|(out, _)| out == once)?;
        outside.owed.take()
    }

    /// The message handed over under `once` did not go out; the answer owed for it, which then hears why rather than
    /// the composer taking the text back.
    pub(crate) fn failed(&mut self, once: &str) -> Option<Owed> {
        self.take(once)?.owed
    }

    /// Every message sent from the iPhone with its command, by the message's id.
    pub(crate) fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        self.sent.iter().map(|(id, command)| (id.as_str(), command.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    type Heard = Rc<RefCell<Vec<(&'static str, Result<(), Unsent>)>>>;

    fn dispatching(commands: &mut Commands, command: &'static str, heard: &Heard) {
        let heard = Rc::clone(heard);
        let owed = Owed::new(move |result| heard.borrow_mut().push((command, result)));
        commands.dispatching(Some(command), owed);
    }

    fn why() -> Unsent {
        Unsent::Refused(Explained("no".into()))
    }

    #[test]
    fn a_queued_message_keeps_its_command_until_it_goes_out_whatever_goes_before_it() {
        let (mut commands, heard) = (Commands::default(), Heard::default());
        // One typed on the Mac waits at place 0, the iPhone's behind it, all with the same text.
        for (place, command) in [(1, "c1"), (2, "c2"), (3, "c3")] {
            dispatching(&mut commands, command, &heard);
            commands.joined(place);
            commands.dispatched().expect("queued in the tab").pay(Ok(()));
        }
        for (once, id) in [("p0", "m0"), ("p1", "m1")] {
            commands.left(0);
            commands.going(once);
            assert!(commands.sent(once, Some(id)).is_none(), "answered as it was queued");
        }
        commands.left(0);
        commands.going("p2");
        commands.put_before(1);
        commands.back("p2", 0);
        commands.left(1);
        commands.going("p3");
        commands.left(0);
        commands.going("p4");
        commands.sent("p4", Some("m2"));
        commands.sent("p3", Some("m3"));
        let all: Vec<_> = commands.all().collect();
        assert_eq!(all, [("m1", "c1"), ("m2", "c2"), ("m3", "c3")]);
        assert_eq!(heard.borrow().len(), 3);
    }

    #[test]
    fn two_messages_under_way_at_once_get_the_answer_of_their_own() {
        let (mut commands, heard) = (Commands::default(), Heard::default());
        for (command, once) in [("c1", "p1"), ("c2", "p2")] {
            dispatching(&mut commands, command, &heard);
            commands.going(once);
            assert!(commands.dispatched().is_none(), "its answer comes later");
        }
        commands.sent("p2", Some("m2")).expect("owed").pay(Ok(()));
        commands.failed("p1").expect("owed").pay(Err(why()));
        assert_eq!(*heard.borrow(), [("c2", Ok(())), ("c1", Err(why()))]);
        assert_eq!(commands.all().collect::<Vec<_>>(), [("m2", "c2")]);
        assert!(
            commands.failed("typed on the Mac").is_none(),
            "the composer takes it back"
        );
    }

    #[test]
    fn an_unclear_message_is_answered_at_once_and_named_once_it_went_out() {
        let (mut commands, heard) = (Commands::default(), Heard::default());
        dispatching(&mut commands, "c1", &heard);
        commands.going("p1");
        drop(commands.unclear("p1").expect("owed"));
        assert!(
            matches!(heard.borrow()[0], ("c1", Err(Unsent::Unclear(_)))),
            "let go unpaid: unclear"
        );
        assert!(commands.sent("p1", Some("m1")).is_none());
        assert_eq!(commands.all().collect::<Vec<_>>(), [("m1", "c1")]);
    }
}

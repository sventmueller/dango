//! The commands of the iPhone that sent the tab's messages, so the line of each message names its command (E409),
//! and the answer to the command whose message goes out while the iPhone waits for it (E408): once the session
//! said whether it went out, which a session in the server says later (E430).

use std::collections::VecDeque;

use ide_core::explain::Explained;
use ide_thread::UserMessage;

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

/// A message sent from outside the tab whose sender waits for its answer, and whether it was handed to the session.
struct Answering {
    message: UserMessage,
    owed: Owed,
    going: bool,
}

#[derive(Default)]
pub(crate) struct Commands {
    /// The messages from the iPhone that have not gone out yet, with their command.
    waiting: VecDeque<(UserMessage, String)>,
    /// The command of the message going out now.
    current: Option<String>,
    /// The command of each message that went out, by the message's id in the thread.
    sent: VecDeque<(String, String)>,
    /// The messages from outside the tab whose answer is owed.
    answers: Vec<Answering>,
}

/// Whether `a` and `b` say the same, whatever id each carries.
fn same(a: &UserMessage, b: &UserMessage) -> bool {
    a.text == b.text && a.attachments == b.attachments
}

impl Commands {
    /// `message` from the iPhone's command `command` is about to be dispatched.
    pub(crate) fn wait(&mut self, message: &UserMessage, command: &str) {
        if self.waiting.len() == KEPT {
            self.waiting.pop_front();
        }
        self.waiting.push_back((message.clone(), command.to_owned()));
    }

    /// `message` goes out now.
    pub(crate) fn delivering(&mut self, message: &UserMessage) {
        let at = self.waiting.iter().position(|(waiting, _)| same(waiting, message));
        self.current = at.and_then(|at| self.waiting.remove(at)).map(|(_, command)| command);
    }

    /// The message going out went out under `id`, the agent's or the app's own.
    pub(crate) fn sent(&mut self, id: Option<&str>) {
        let (Some(id), Some(command)) = (id, self.current.take()) else {
            return;
        };
        if self.sent.len() == KEPT {
            self.sent.pop_front();
        }
        self.sent.push_back((id.to_owned(), command));
    }

    /// Every message sent from the iPhone with its command, by the message's id.
    pub(crate) fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        self.sent.iter().map(|(id, command)| (id.as_str(), command.as_str()))
    }

    /// `message` from outside the tab is dispatched now; `owed` is answered once the session said whether it went
    /// out.
    pub(crate) fn answer_when(&mut self, message: &UserMessage, owed: Owed) {
        if self.answers.len() == KEPT {
            self.answers.remove(0);
        }
        self.answers.push(Answering {
            message: message.clone(),
            owed,
            going: false,
        });
    }

    /// `message` is handed to the session now.
    pub(crate) fn going(&mut self, message: &UserMessage) {
        let found = (self.answers.iter_mut()).find(|answering| !answering.going && same(&answering.message, message));
        if let Some(answering) = found {
            answering.going = true;
        }
    }

    /// The answer owed for `message` where its dispatch did not hand it to the session, as the tab queued it.
    pub(crate) fn queued(&mut self, message: &UserMessage) -> Option<Owed> {
        let at = (self.answers.iter()).position(|answering| !answering.going && same(&answering.message, message))?;
        Some(self.answers.remove(at).owed)
    }

    /// The answer owed for `message`, which the session settled.
    pub(crate) fn settle(&mut self, message: &UserMessage) -> Option<Owed> {
        let at = (self.answers.iter()).position(|answering| same(&answering.message, message))?;
        Some(self.answers.remove(at).owed)
    }

    /// `message`, the one going out, did not; the answer owed for it, which then hears why rather than the composer
    /// taking the text back.
    pub(crate) fn failed(&mut self, message: &UserMessage) -> Option<Owed> {
        self.current = None;
        self.settle(message)
    }
}

#[cfg(test)]
mod tests {
    use ide_core::explain::Explained;

    use super::*;

    fn of<'a>(commands: &'a Commands, id: &str) -> Option<&'a str> {
        commands.all().find(|(sent, _)| *sent == id).map(|(_, command)| command)
    }

    fn message(text: &str) -> UserMessage {
        UserMessage {
            text: text.into(),
            ..UserMessage::default()
        }
    }

    #[test]
    fn a_queued_message_keeps_its_command_until_it_goes_out_under_its_id() {
        let mut commands = Commands::default();
        commands.wait(&message("first"), "c1");
        commands.wait(&message("second"), "c2");
        commands.delivering(&message("typed on the Mac"));
        commands.sent(Some("m0"));
        let waiting = UserMessage {
            message_id: Some("waiting-x".into()),
            ..message("second")
        };
        commands.delivering(&waiting);
        commands.sent(Some("m2"));
        commands.delivering(&message("first"));
        commands.sent(Some("m1"));
        assert_eq!(of(&commands, "m0"), None);
        assert_eq!(of(&commands, "m1"), Some("c1"));
        assert_eq!(of(&commands, "m2"), Some("c2"));
        assert_eq!(commands.all().count(), 2);
    }

    #[test]
    fn a_failure_goes_to_the_sender_only_while_it_waits() {
        let mut commands = Commands::default();
        let why = Unsent::Unclear(Explained("no answer".into()));
        commands.wait(&message("a"), "c1");
        commands.delivering(&message("a"));
        assert!(
            commands.failed(&message("a")).is_none(),
            "typed on the Mac: the composer takes it back"
        );
        commands.sent(Some("m1"));
        assert_eq!(of(&commands, "m1"), None, "a message that failed has no command");
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (first, second) = (heard.clone(), heard.clone());
        commands.answer_when(&message("b"), Owed::new(move |result| first.borrow_mut().push(result)));
        commands.going(&message("b"));
        assert!(
            commands.queued(&message("b")).is_none(),
            "handed to the session: its answer comes later"
        );
        commands.failed(&message("b")).expect("owed").pay(Err(why.clone()));
        commands.answer_when(&message("c"), Owed::new(move |result| second.borrow_mut().push(result)));
        drop(commands.queued(&message("c")).expect("queued in the tab"));
        assert_eq!(heard.borrow()[0], Err(why));
        assert!(
            matches!(heard.borrow()[1], Err(Unsent::Unclear(_))),
            "let go unpaid: unclear"
        );
    }
}

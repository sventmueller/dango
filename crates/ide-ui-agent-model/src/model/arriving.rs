//! The messages the user sent whose files or page are still read: each goes out once it is complete and every one sent
//! before it did, and until then the outbox keeps it as it was typed.

use std::collections::VecDeque;

use ide_thread::{Attachment, UserMessage};

/// Names one of the messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u64);

struct Message {
    ticket: Ticket,
    typed: UserMessage,
    /// What goes out, once everything it mentions was read.
    complete: Option<UserMessage>,
}

#[derive(Default)]
pub struct Arriving {
    messages: VecDeque<Message>,
    last: u64,
}

impl Arriving {
    /// The user sent `typed`, which is not complete yet.
    pub fn begin(&mut self, typed: UserMessage) -> Ticket {
        self.last += 1;
        let ticket = Ticket(self.last);
        self.messages.push_back(Message {
            ticket,
            typed,
            complete: None,
        });
        ticket
    }

    /// The message of `ticket` goes out as `message`.
    pub fn complete(&mut self, ticket: Ticket, message: UserMessage) {
        if let Some(found) = self.messages.iter_mut().find(|m| m.ticket == ticket) {
            found.complete = Some(message);
        }
    }

    /// The message of `ticket` could not be read and does not go out; what the user typed.
    pub fn take_back(&mut self, ticket: Ticket) -> Option<UserMessage> {
        let at = self.messages.iter().position(|m| m.ticket == ticket)?;
        self.messages.remove(at).map(|m| m.typed)
    }

    /// The message sent first, once it is complete.
    pub fn take_next(&mut self) -> Option<UserMessage> {
        self.messages.front()?.complete.as_ref()?;
        self.messages.pop_front()?.complete
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// The draft that keeps the messages as they were typed, before `text` and `attachments`, what the composer holds.
    pub fn before(&self, text: String, attachments: Vec<Attachment>) -> (String, Vec<Attachment>) {
        (self.messages.iter().rev()).fold((text, attachments), |(text, attachments), message| {
            super::outbox::returned(&message.typed, &text, attachments)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str) -> UserMessage {
        UserMessage {
            text: text.into(),
            attachments: Vec::new(),
            message_id: None,
            actor: None,
        }
    }

    #[test]
    fn a_later_message_waits_for_the_one_whose_files_are_still_read() {
        let mut arriving = Arriving::default();
        let files = arriving.begin(message("Fix @a.rs"));
        let plain = arriving.begin(message("And then test"));
        arriving.complete(plain, message("And then test"));
        assert_eq!(arriving.take_next(), None);
        arriving.complete(files, message("Fix a.rs"));
        assert_eq!(arriving.take_next(), Some(message("Fix a.rs")));
        assert_eq!(arriving.take_next(), Some(message("And then test")));
        assert!(arriving.is_empty());
    }

    #[test]
    fn a_message_still_read_is_kept_as_typed_before_the_draft_and_can_come_back() {
        let mut arriving = Arriving::default();
        let first = arriving.begin(message("one"));
        arriving.begin(message("two"));
        assert_eq!(arriving.before("three".into(), Vec::new()).0, "one\n\ntwo\n\nthree");
        assert_eq!(arriving.take_back(first), Some(message("one")));
        assert_eq!(arriving.take_back(first), None);
        assert_eq!(arriving.before(String::new(), Vec::new()).0, "two");
    }
}

//! What a compose field takes along besides its text, without AppKit (E98): the attachments and those still on their
//! way into them.

use ide_thread::Attachment;

#[derive(Default)]
pub(crate) struct Attached {
    list: Vec<Attachment>,
    /// The attachments still read or converted, by the id `arriving` gave them, with the place in `list` they take,
    /// so they keep the order in which the user added them.
    waiting: Vec<(u64, usize)>,
    next: u64,
    /// The user sent the message meanwhile, so it goes out once the last attachment is there.
    send: bool,
}

impl Attached {
    pub(crate) fn list(&self) -> &[Attachment] {
        &self.list
    }

    pub(crate) fn attach(&mut self, attachments: impl IntoIterator<Item = Attachment>) {
        self.list.extend(attachments);
    }

    pub(crate) fn replace(&mut self, attachments: Vec<Attachment>) {
        self.list = attachments;
        self.clamp_waiting();
    }

    pub(crate) fn remove(&mut self, index: usize) {
        if index < self.list.len() {
            self.list.remove(index);
            for (_, at) in &mut self.waiting {
                if *at > index {
                    *at -= 1;
                }
            }
        }
    }

    pub(crate) fn take(&mut self) -> Vec<Attachment> {
        let list = std::mem::take(&mut self.list);
        self.clamp_waiting();
        list
    }

    fn clamp_waiting(&mut self) {
        let len = self.list.len();
        for (_, at) in &mut self.waiting {
            *at = (*at).min(len);
        }
    }

    /// Notes that attachments are on their way, after those there are now; the id `arrived` takes for them.
    pub(crate) fn arriving(&mut self) -> u64 {
        self.next += 1;
        self.waiting.push((self.next, self.list.len()));
        self.next
    }

    /// How many pastes and drops still wait for their attachments.
    pub(crate) fn arrivals(&self) -> usize {
        self.waiting.len()
    }

    /// Puts the attachments that arrived for `id` in their place, `None` when they failed; whether the message the user
    /// sent meanwhile goes out now. A message whose attachment failed stays in the field.
    pub(crate) fn arrived(&mut self, id: u64, attachments: Option<Vec<Attachment>>) -> bool {
        let Some(slot) = self.waiting.iter().position(|(waiting, _)| *waiting == id) else {
            return false;
        };
        let (_, at) = self.waiting.remove(slot);
        match attachments {
            Some(attachments) => {
                let (at, count) = (at.min(self.list.len()), attachments.len());
                self.list.splice(at..at, attachments);
                for (other, place) in &mut self.waiting {
                    if *place > at || (*place == at && *other > id) {
                        *place += count;
                    }
                }
            }
            None => self.send = false,
        }
        self.waiting.is_empty() && std::mem::take(&mut self.send)
    }

    /// Whether the message waits for an attachment on its way; it then goes out with `arrived`.
    pub(crate) fn holds_send(&mut self) -> bool {
        self.send = !self.waiting.is_empty();
        self.send
    }

    /// Whether anything goes along besides the text, or is on its way.
    pub(crate) fn has_any(&self) -> bool {
        !self.list.is_empty() || !self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Attachment {
        Attachment::File {
            path: name.into(),
            lines: None,
        }
    }

    fn names(attached: &Attached) -> Vec<String> {
        attached
            .list()
            .iter()
            .map(|a| match a {
                Attachment::File { path, .. } => path.to_string_lossy().into_owned(),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn a_message_sent_before_its_attachments_waits_for_them_and_stays_when_one_fails() {
        let mut attached = Attached::default();
        assert!(!attached.holds_send(), "nothing is on its way");
        let first = attached.arriving();
        let second = attached.arriving();
        assert!(attached.has_any() && attached.holds_send());
        assert!(
            !attached.arrived(second, Some(vec![])),
            "another attachment is on its way"
        );
        assert!(!attached.arrived(second, Some(vec![])), "an answer counts once");
        assert!(
            attached.arrived(first, Some(vec![])),
            "it goes out once, after the last"
        );
        assert!(!attached.arrived(first, Some(vec![])));
        let third = attached.arriving();
        assert!(!attached.arrived(third, Some(vec![])), "nobody sent it");
        let fourth = attached.arriving();
        assert!(attached.holds_send());
        assert!(!attached.arrived(fourth, None), "the attachment failed");
        assert!(!attached.holds_send());
    }

    #[test]
    fn slow_attachments_keep_the_order_in_which_they_were_added() {
        let mut attached = Attached::default();
        attached.attach([file("a")]);
        let slow = attached.arriving();
        attached.attach([file("c")]);
        let slower = attached.arriving();
        let failed = attached.arriving();
        attached.attach([file("x"), file("f")]);
        attached.remove(2);
        assert!(!attached.arrived(slower, Some(vec![file("d"), file("e")])));
        assert!(!attached.arrived(failed, None));
        assert!(!attached.arrived(slow, Some(vec![file("b")])));
        assert_eq!(names(&attached), ["a", "b", "c", "d", "e", "f"]);
        assert_eq!(attached.arrivals(), 0);
    }

    #[test]
    fn attachments_arriving_after_the_list_was_taken_still_arrive() {
        let mut attached = Attached::default();
        attached.attach([file("a"), file("b")]);
        let late = attached.arriving();
        assert_eq!(attached.take().len(), 2);
        attached.arrived(late, Some(vec![file("c")]));
        assert_eq!(names(&attached), ["c"]);
    }

    #[test]
    fn an_attachment_goes_along_until_it_is_removed() {
        let mut attached = Attached::default();
        assert!(!attached.has_any());
        attached.attach([file("/p/a.rs")]);
        assert!(attached.has_any());
        attached.remove(1);
        assert!(attached.has_any(), "no attachment has that index");
        attached.remove(0);
        assert!(!attached.has_any());
    }
}

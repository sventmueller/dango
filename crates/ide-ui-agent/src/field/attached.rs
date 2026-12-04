//! What a compose field takes along besides its text, without AppKit (E98): the attachments and the pictures still
//! on their way into them.

use ide_thread::Attachment;

#[derive(Default)]
pub(crate) struct Attached {
    list: Vec<Attachment>,
    /// The pasted and dropped pictures that are still read or converted.
    waiting: usize,
    /// The user sent the message meanwhile, so it goes out once the last picture is there.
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
    }

    pub(crate) fn remove(&mut self, index: usize) {
        if index < self.list.len() {
            self.list.remove(index);
        }
    }

    pub(crate) fn take(&mut self) -> Vec<Attachment> {
        std::mem::take(&mut self.list)
    }

    /// Notes that pictures are on their way into the attachments.
    pub(crate) fn arriving(&mut self) {
        self.waiting += 1;
    }

    /// How many pastes and drops still wait for their pictures.
    pub(crate) fn arrivals(&self) -> usize {
        self.waiting
    }

    /// Attaches the pictures that arrived, `None` when that failed; whether the message the user sent meanwhile goes
    /// out now. A message whose picture failed stays in the field.
    pub(crate) fn arrived(&mut self, pictures: Option<Vec<Attachment>>) -> bool {
        self.waiting = self.waiting.saturating_sub(1);
        match pictures {
            Some(pictures) => self.attach(pictures),
            None => self.send = false,
        }
        self.waiting == 0 && std::mem::take(&mut self.send)
    }

    /// Whether the message waits for a picture on its way; it then goes out with `arrived`.
    pub(crate) fn holds_send(&mut self) -> bool {
        self.send = self.waiting > 0;
        self.send
    }

    /// Whether anything goes along besides the text, or is on its way.
    pub(crate) fn has_any(&self) -> bool {
        !self.list.is_empty() || self.waiting > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_sent_before_its_picture_waits_for_it_and_stays_when_it_fails() {
        let mut attached = Attached::default();
        assert!(!attached.holds_send(), "nothing is on its way");
        attached.arriving();
        attached.arriving();
        assert!(attached.has_any() && attached.holds_send());
        assert!(!attached.arrived(Some(vec![])), "another picture is on its way");
        assert!(attached.arrived(Some(vec![])));
        attached.arriving();
        assert!(!attached.arrived(Some(vec![])), "nobody sent it");
        attached.arriving();
        assert!(attached.holds_send());
        assert!(!attached.arrived(None), "the picture failed");
        assert!(!attached.holds_send());
    }

    #[test]
    fn an_attachment_goes_along_until_it_is_removed() {
        let mut attached = Attached::default();
        assert!(!attached.has_any());
        attached.attach([Attachment::File {
            path: "/p/a.rs".into(),
            lines: None,
        }]);
        assert!(attached.has_any());
        attached.remove(1);
        assert!(attached.has_any(), "no attachment has that index");
        attached.remove(0);
        assert!(!attached.has_any());
    }
}

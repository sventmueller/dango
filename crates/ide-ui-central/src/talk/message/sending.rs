//! How a message leaves the field: its files are read, it goes to the server, and the field empties once that took it.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Instant;

use dispatch2::MainThreadBound;
use ide_central::wire::{AttachedFile, Call, DraftAttachment, SaidFile};
use ide_core::explain::Explained;
use ide_thread::Attachment;
use ide_ui_common::panel::announce;
use ide_ui_common::util::{main_soon, spawn};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSUUID;
use splat_i18n::t;

use super::{Message, files};
use crate::host::{ask, ask_talk};

/// A message on its way; one sent again after it failed counts once.
#[derive(Clone)]
pub(super) struct Going {
    once: String,
    text: String,
    files: Vec<SaidFile>,
}

impl Message {
    /// Return and the send button: ends a dictation to send its text, else sends what stands in the field.
    pub(super) fn submit(&self) {
        if !self.send_dictation() {
            self.submit_typed();
        }
    }

    /// Sends what stands in the field.
    pub(super) fn submit_typed(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        if ui.field.holds_send() {
            return;
        }
        let (text, attached) = (self.text().trim().to_owned(), ui.field.attachments());
        if (text.is_empty() && attached.is_empty()) || !self.begin(!attached.is_empty()) {
            return;
        }
        if attached.is_empty() {
            return self.go(text, Vec::new(), Vec::new());
        }
        if !self.ivars().takes_files.get() {
            let why = t("Dieser Server ist zu alt dafür. Aktualisiere ihn.");
            return self.failed(why.to_owned());
        }
        let slot = Rc::new(RefCell::new(Some((Weak::from(self), text, attached.clone()))));
        let back = MainThreadBound::new(Rc::clone(&slot), self.mtm());
        let started = spawn("central-say", move || {
            let read = files::encoded(attached);
            main_soon(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let waiting = back.into_inner(mtm).take();
                if let Some((me, text, attached)) = waiting.and_then(|(me, text, sent)| Some((me.load()?, text, sent)))
                {
                    match read {
                        Ok(files) => me.go(text, files, attached),
                        Err(why) => me.failed(why.0),
                    }
                }
            });
        });
        if let Err(why) = started {
            slot.take();
            self.failed(why.0);
        }
    }

    /// Says once more what the user said before with the `files` of its entry, which only the server has.
    pub(in crate::talk) fn again(&self, entry: u64, text: String, files: Vec<DraftAttachment>) {
        if self.begin(!files.is_empty()) {
            self.gather(entry, text, files.into(), Vec::new());
        }
    }

    fn gather(&self, entry: u64, text: String, mut left: VecDeque<DraftAttachment>, mut read: Vec<SaidFile>) {
        let Some(file) = left.pop_front() else {
            return self.go(text, read, Vec::new());
        };
        let me = Weak::from(self);
        let call = Call::ReadSaidFile { entry, file: file.id };
        ask::<AttachedFile>(call, move |answer| {
            let Some(me) = me.load() else { return };
            match answer {
                Ok(AttachedFile { name, content }) => {
                    read.push(SaidFile { name, content });
                    me.gather(entry, text, left, read);
                }
                Err(Explained(why)) => me.failed(why),
            }
        });
    }

    /// Takes the field for one message, `with_files` or without; whether one can go now.
    fn begin(&self, with_files: bool) -> bool {
        if !self.ivars().can.get() || self.ivars().is_busy.replace(true) {
            return false;
        }
        self.ivars().problem.replace(None);
        self.show_upload(with_files);
        self.show_button();
        true
    }

    /// Asks the server to take `text` with `files`, which are `attached` in the field.
    fn go(&self, text: String, files: Vec<SaidFile>, attached: Vec<Attachment>) {
        let again = self.ivars().going.take();
        let again = again.filter(|going| going.text == text && going.files == files);
        let going = again.unwrap_or_else(|| Going {
            once: NSUUID::new().UUIDString().to_string(),
            text,
            files,
        });
        self.ivars().going.replace(Some(going.clone()));
        let Going { once, text, files } = going;
        let me = Weak::from(self);
        let call = Call::Say {
            once,
            text: text.clone(),
            project: None,
            spoken: false,
            files,
        };
        ask_talk(call, move |done| {
            let Some(me) = me.load() else { return };
            match done {
                Ok(()) => me.said(&text, &attached),
                Err(why) => me.failed(why.0),
            }
        });
    }

    /// The server took `text` with what was `attached`; what the user added since stays in the field.
    fn said(&self, text: &str, attached: &[Attachment]) {
        self.ivars().going.replace(None);
        self.ivars().sent.set(Some(Instant::now()));
        if let Some(ui) = self.ivars().ui.get() {
            if self.text().trim() == text {
                ui.field.clear();
            }
            if !attached.is_empty() {
                let mut left = ui.field.attachments();
                left.retain(|one| !attached.contains(one));
                ui.field.set_attachments(left);
            }
        }
        self.to_end();
        self.rest(None);
    }

    /// Says above the field `why` something did not work; what stands in the field stays.
    pub(in crate::talk) fn failed(&self, why: String) {
        announce(self.mtm(), &why);
        self.rest(Some(why));
    }

    fn rest(&self, problem: Option<String>) {
        self.ivars().is_busy.set(false);
        self.ivars().problem.replace(problem);
        self.show_upload(false);
        crate::talk_changed();
    }
}

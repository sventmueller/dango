//! The prompts the thread screen sends: on their way only once they are in the outbox (E411, E413), which the
//! deliverer sends and sends again under their ids (E410, E414); the answers reach their rows, and a prompt that can
//! no longer go goes back into the input field.

use std::path::PathBuf;

use ide_companion::{Action, Image, Line, image_field};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly};

use super::ThreadController;
use super::attach::picture;
use ide_companion::prompts::{Retry, Unsent, retry};

use crate::feed::Sending;
use crate::link;
use crate::outbox::Entry;
use crate::outbox::deliver::{self, Outcome};
use crate::outbox::send::{self, now};
use crate::sent_images;

impl ThreadController {
    /// Sends `text` with the JPEG files of `images` and their names as a new prompt.
    pub(super) fn prompt(&self, text: String, images: Vec<(PathBuf, Option<String>)>) {
        self.prompt_instead(None, text, images);
    }

    /// [`Self::prompt`] in place of prompt `old`, whose row goes once the new one is kept (C19).
    fn prompt_instead(&self, old: Option<String>, text: String, images: Vec<(PathBuf, Option<String>)>) {
        let action = Action::Prompt {
            session: self.session(),
            text,
            images: (images.iter().enumerate())
                .map(|(at, (_, name))| Image {
                    name: name.clone(),
                    media_type: "image/jpeg".into(),
                    field: image_field(at),
                    data: None,
                })
                .collect(),
        };
        let mut entry = Entry::new(
            link::command(action),
            images.into_iter().map(|(path, _)| path).collect(),
        );
        if let Some(listed) = self.listed_now() {
            (entry.tab, entry.agent) = (listed.tab, listed.agent);
            entry.workspace = Some(listed.workspace);
        }
        let id = entry.command.id.clone();
        {
            let mut feed = self.ivars().feed.borrow_mut();
            feed.prompt(&id, entry.text(), entry.images.clone(), entry.command.sent);
            entry.known = feed.known(&id);
        }
        self.ivars().stuck.set(true);
        if self.ivars().demo {
            if let Some(old) = &old {
                self.ivars().feed.borrow_mut().forget(old);
            }
            return self.redraw();
        }
        self.redraw();
        let weak = Weak::from(self);
        send::keep_instead(self.mtm(), old.clone(), entry, move |mtm, kept| {
            let this = weak.load();
            match kept {
                Ok(()) => {
                    if let (Some(this), Some(old)) = (&this, &old) {
                        this.ivars().feed.borrow_mut().forget(old);
                        this.redraw();
                    }
                    deliver::pump(mtm);
                }
                Err(unkept) => {
                    let Some(this) = this else { return };
                    let why = Sending::Failed(unkept.reason().to_owned());
                    this.ivars().feed.borrow_mut().failed(&id, why);
                    this.redraw();
                }
            }
        });
    }

    /// Sends prompt `id` once more: under its id while the Mac may still carry it out, as a new prompt once it refused
    /// it or it is no longer in the outbox (E412).
    pub(super) fn retry(&self, id: &str) {
        let (weak, id) = (Weak::from(self), id.to_owned());
        send::then(self.mtm(), move |_, ready| {
            if let Some(this) = weak.load() {
                this.retry_read(&id, ready);
            }
        });
    }

    /// [`Self::retry`] once the outbox's file was read, or could not be (`ready` false); only a refused prompt then
    /// goes again as a new one, as the outbox may still hold the others under their ids.
    fn retry_read(&self, id: &str, ready: bool) {
        let Some(sent) = self.ivars().feed.borrow().sent(id) else {
            return;
        };
        let kept = send::get(self.mtm(), id);
        match retry(&sent, kept.as_ref(), ready, now()) {
            Retry::Wait => return,
            Retry::Again => {
                self.ivars().feed.borrow_mut().resending(id);
                send::again(self.mtm(), id);
                deliver::again(self.mtm(), id);
                return self.redraw();
            }
            Retry::Unsent(why) => {
                if why == Unsent::Expired {
                    crate::diag::note(id, "expired");
                }
                self.ivars().feed.borrow_mut().failed(id, Sending::Unsent(why));
                return self.redraw();
            }
            Retry::New => {}
        }
        self.send_anew(id);
    }

    /// Sends prompt `id` again as a new command, which runs it once more should the first have arrived after all.
    pub(super) fn send_anew(&self, id: &str) {
        let Some(sent) = self.ivars().feed.borrow().sent(id) else {
            return;
        };
        crate::diag::note(id, "sent anew");
        let images = sent.images.into_iter().map(|path| (path, None)).collect();
        self.prompt_instead(Some(id.to_owned()), sent.text, images);
    }

    /// Puts prompt `id`, which can no longer go under its id, back into the input field with the images still there,
    /// and drops its row (E413).
    pub(super) fn recall(&self, id: &str) {
        let Some(sent) = self.ivars().feed.borrow().sent(id) else {
            return;
        };
        crate::diag::note(id, "put back into the input field");
        self.ivars().feed.borrow_mut().forget(id);
        send::settle(&[id.to_owned()]);
        if let Some(bar) = self.ivars().bar.get() {
            let typed = bar.typed();
            bar.set_typed(&match (typed.is_empty(), sent.text.is_empty()) {
                (true, _) => sent.text.clone(),
                (false, true) => typed,
                (false, false) => format!("{typed}\n{}", sent.text),
            });
        }
        for path in sent.images.into_iter().filter(|path| path.exists()) {
            if self.room() == 0 {
                break;
            }
            let thumb = self.ivars().thumbs.borrow().get(&path).cloned();
            if let Some(thumb) = thumb.or_else(|| picture(&path)) {
                self.attach(path, thumb, None);
            }
        }
        self.redraw();
    }

    /// Shows the prompts to this thread that wait in the outbox, as after a relaunch, also those that can no longer
    /// go; from then on, the deliverer's answers reach their rows.
    pub(super) fn take_outbox(&self) {
        let mtm = self.mtm();
        let weak = Weak::from(self);
        send::then(mtm, move |_, _| {
            if let Some(this) = weak.load() {
                this.restore_outbox();
            }
        });
        let weak = Weak::from(self);
        deliver::watch(mtm, move |id, outcome| {
            let Some(this) = weak.load() else {
                return false;
            };
            this.answered(id, outcome);
            true
        });
    }

    /// Shows the prompts of the outbox, once it was read, and notes those whose rows say they no longer go as seen.
    pub(super) fn restore_outbox(&self) {
        let at = now();
        let mut seen = Vec::new();
        {
            let mut feed = self.ivars().feed.borrow_mut();
            for entry in send::of_thread(self.mtm(), &self.session(), self.tab().as_deref()) {
                let failure = Sending::restored(&entry, at);
                if failure.is_some() || entry.hold(at).is_some() {
                    seen.push(entry.command.id.clone());
                }
                let known = entry.known.as_ref().map(|known| known.iter().copied().collect());
                let shown = (entry.text(), entry.images.clone(), entry.command.sent);
                feed.restore(&entry.command.id, shown, known, failure);
            }
        }
        send::seen(self.mtm(), &seen);
        self.redraw();
    }

    /// Keeps the photos of the prompts that `arrived`, by command id, for their lines, which show them at once from the
    /// thumbnails here.
    pub(super) fn keep_photos(&self, arrived: Vec<(String, Vec<PathBuf>)>) {
        if let Some(folder) = sent_images::folder() {
            let mut thumbs = self.ivars().thumbs.borrow_mut();
            for (command, images) in &arrived {
                for (at, image) in images.iter().enumerate() {
                    if let Some(thumb) = thumbs.remove(image) {
                        thumbs.insert(sent_images::file(&folder, command, at), thumb);
                    }
                }
            }
        }
        sent_images::keep(arrived);
    }

    /// Loads the photos kept of user line `line` into the thumbnails, so its cell shows them.
    pub(super) fn cache_photos(&self, line: &Line) {
        let (Some(command), Some(folder)) = (&line.command, sent_images::folder()) else {
            return;
        };
        let mut thumbs = self.ivars().thumbs.borrow_mut();
        for path in sent_images::files(&folder, command) {
            if thumbs.contains_key(&path) {
                continue;
            }
            match picture(&path) {
                Some(photo) => thumbs.insert(path, photo),
                None => break,
            };
        }
    }

    /// Notes on the row of prompt `id`, if this thread shows it, what the Mac answered.
    fn answered(&self, id: &str, outcome: &Outcome) {
        {
            let mut feed = self.ivars().feed.borrow_mut();
            if !feed.hear(id, outcome) {
                return;
            }
        }
        if matches!(outcome, Outcome::Refused(_)) {
            send::seen(self.mtm(), &[id.to_owned()]);
        }
        self.redraw();
        self.poll();
    }
}

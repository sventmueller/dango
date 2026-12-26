//! What the user writes and sends: the draft with its images, and the prompts on their way, which go only once they are
//! in the outbox (E411, E413); the deliverer sends them and sends them again under their ids (E410, E414), and one
//! that can no longer go goes back into the input field.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use ide_companion::Line;
use ide_companion::prompts::Unsent;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::UIImage;

use super::ThreadController;
use super::attach::picture;
use crate::deliver;
use crate::feed::Sending;
use crate::link;
use crate::outbox::Outcome;
use crate::prompts::{self, now};
use crate::sent_images;
use crate::thread_model::draft::{Draft, Picked, recalled};
use crate::thread_model::photos::Photos;
use crate::thread_model::sending::{self, Again};

type Thumb = Retained<UIImage>;

/// How often the screen looks whether it can say what is missing.
const UNCOVERED: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Composer {
    pub(super) draft: RefCell<Draft<Thumb>>,
    /// The thumbnails of the images sent, for their bubbles.
    pub(super) photos: RefCell<Photos<Thumb>>,
}

impl Composer {
    /// How many more images the next prompt takes.
    pub(super) fn room(&self) -> usize {
        self.draft.borrow().room()
    }

    /// Attaches `picked` to the next prompt of `thread`, or says that it could not.
    pub(super) fn attach(&self, thread: &ThreadController, picked: Option<Picked<Thumb>>) {
        match picked {
            Some(picked) => self.draft.borrow_mut().attach(picked),
            None => self.draft.borrow_mut().lose(1),
        }
        thread.show_images();
        Self::tell_lost(thread);
    }

    /// Tells the user which images are not in the draft, once nothing covers `thread`, such as the picker they came from.
    fn tell_lost(thread: &ThreadController) {
        if thread.presentedViewController().is_some() {
            let weak = Weak::from(thread);
            return crate::later::after(thread.mtm(), UNCOVERED, move |_| {
                if let Some(thread) = weak.load() {
                    Self::tell_lost(&thread);
                }
            });
        }
        let lost = thread.ivars().composer.draft.borrow_mut().take_lost();
        if let Some((title, why)) = lost {
            crate::ui_helpers::alert(thread, &title, &why);
        }
    }

    pub(super) fn send(&self, thread: &ThreadController, text: String) {
        let picked = self.draft.borrow_mut().take();
        let mut images = Vec::with_capacity(picked.len());
        {
            let mut photos = self.photos.borrow_mut();
            for picked in picked {
                photos.put(picked.path.clone(), picked.thumb);
                images.push((picked.path, picked.name));
            }
        }
        thread.show_images();
        self.prompt(thread, None, text, images);
    }

    /// Sends `text` with the JPEG files of `images` and their names, in place of prompt `old`, whose row goes once the
    /// new one is kept.
    fn prompt(
        &self,
        thread: &ThreadController,
        old: Option<String>,
        text: String,
        images: Vec<(PathBuf, Option<String>)>,
    ) {
        let ivars = thread.ivars();
        let (files, names): (Vec<PathBuf>, Vec<Option<String>>) = images.into_iter().unzip();
        let command = link::command(sending::prompt(thread.session(), text, names.into_iter()));
        let entry = sending::note(
            &mut ivars.feed.borrow_mut(),
            command,
            files,
            ivars.listing.borrow().last(),
        );
        let id = entry.command.id.clone();
        thread.stick_to_end();
        if ivars.demo {
            if let Some(old) = &old {
                ivars.feed.borrow_mut().forget(old);
            }
            return thread.redraw();
        }
        thread.redraw();
        let weak = Weak::from(thread);
        prompts::keep_instead(thread.mtm(), old.clone(), entry, move |mtm, kept| {
            let thread = weak.load();
            match kept {
                Ok(()) => {
                    if let (Some(thread), Some(old)) = (&thread, &old) {
                        thread.ivars().feed.borrow_mut().forget(old);
                        thread.redraw();
                    }
                    deliver::pump(mtm);
                }
                Err(unkept) => {
                    let Some(thread) = thread else { return };
                    let why = Sending::Failed(unkept.reason().to_owned());
                    thread.ivars().feed.borrow_mut().failed(&id, why);
                    thread.redraw();
                }
            }
        });
    }

    /// Sends prompt `id` of `thread` once more: under its id while the Mac may still carry it out, as a new prompt once
    /// it refused it or it is no longer in the outbox.
    pub(super) fn retry(thread: &ThreadController, id: &str) {
        let (weak, id) = (Weak::from(thread), id.to_owned());
        prompts::then(thread.mtm(), move |mtm, ready| {
            if let Some(thread) = weak.load() {
                thread.ivars().composer.retry_read(&thread, mtm, &id, ready);
            }
        });
    }

    /// [`Self::retry`] once the outbox's file was read, or could not be (`ready` false).
    fn retry_read(&self, thread: &ThreadController, mtm: MainThreadMarker, id: &str, ready: bool) {
        let kept = prompts::get(mtm, id);
        let again = sending::again(&mut thread.ivars().feed.borrow_mut(), id, kept.as_ref(), ready, now());
        match again {
            Again::Not => return,
            Again::Anew => return self.send_anew(thread, id),
            Again::Same => {
                prompts::again(mtm, id);
                deliver::again(mtm, id);
            }
            Again::Unsent(why) => {
                if why == Unsent::Expired {
                    crate::diag::note(id, "expired");
                }
            }
        }
        thread.redraw();
    }

    /// Sends prompt `id` again as a new command, which runs it once more should the first have arrived after all.
    pub(super) fn send_anew(&self, thread: &ThreadController, id: &str) {
        let sent = thread.ivars().feed.borrow().sent(id);
        let Some(sent) = sent else { return };
        crate::diag::note(id, "sent anew");
        let images = sent.images.into_iter().map(|path| (path, None)).collect();
        self.prompt(thread, Some(id.to_owned()), sent.text, images);
    }

    /// Puts prompt `id`, which can no longer go under its id, back into the input field with the images still there,
    /// and drops its row.
    pub(super) fn recall(&self, thread: &ThreadController, id: &str) {
        let sent = thread.ivars().feed.borrow().sent(id);
        let Some(sent) = sent else { return };
        crate::diag::note(id, "put back into the input field");
        thread.ivars().feed.borrow_mut().forget(id);
        prompts::settle(&[id.to_owned()]);
        if let Some(bar) = thread.ivars().bar.get() {
            bar.set_typed(&recalled(&bar.typed(), &sent.text));
        }
        for path in sent.images {
            let thumb = self.photos.borrow().get(&path).or_else(|| picture(&path));
            let picked = thumb.filter(|_| path.exists()).map(|thumb| Picked {
                path,
                name: None,
                thumb,
            });
            self.attach(thread, picked);
        }
        thread.redraw();
    }

    /// Shows the prompts to `thread` that wait in the outbox, as after a relaunch, also those that can no longer go;
    /// from then on, the deliverer's answers reach their rows.
    pub(super) fn take_outbox(thread: &ThreadController) {
        let mtm = thread.mtm();
        let weak = Weak::from(thread);
        prompts::then(mtm, move |_, _| {
            if let Some(thread) = weak.load() {
                Self::restore(&thread);
            }
        });
        let weak = Weak::from(thread);
        deliver::watch(mtm, move |id, outcome| {
            let Some(thread) = weak.load() else {
                return false;
            };
            Self::answered(&thread, id, outcome);
            true
        });
    }

    /// Shows the prompts of the outbox, once it was read, and notes those whose rows say they no longer go as seen.
    pub(super) fn restore(thread: &ThreadController) {
        let (mtm, ivars) = (thread.mtm(), thread.ivars());
        let entries = prompts::of_thread(mtm, &thread.session(), ivars.listing.borrow().tab());
        let seen = sending::restore(&mut ivars.feed.borrow_mut(), entries, now());
        prompts::seen(mtm, &seen);
        thread.redraw();
    }

    /// Notes on the row of prompt `id`, if `thread` shows it, what the Mac answered.
    fn answered(thread: &ThreadController, id: &str, outcome: &Outcome) {
        let shown = thread.ivars().feed.borrow_mut().hear(id, outcome);
        if !shown {
            return;
        }
        if matches!(outcome, Outcome::Refused(_)) {
            prompts::seen(thread.mtm(), &[id.to_owned()]);
        }
        thread.redraw();
        thread.poll();
    }

    /// Keeps the photos of the prompts that `arrived`, by command id, for their lines, which show them at once from the
    /// thumbnails here.
    pub(super) fn keep_photos(&self, arrived: Vec<(String, Vec<PathBuf>)>) {
        if let Some(folder) = sent_images::folder() {
            self.photos.borrow_mut().arrived(&folder, &arrived);
        }
        super::attach::keep_photos(arrived);
    }

    /// Loads the photos kept of user line `line` into the thumbnails, so its cell shows them.
    pub(super) fn cache_photos(&self, line: &Line) {
        if let Some(folder) = sent_images::folder() {
            self.photos.borrow_mut().fill(&folder, line, picture);
        }
    }
}

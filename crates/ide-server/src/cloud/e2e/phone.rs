//! The iPhone as the harness plays it: the shared outbox, deliverer, prompt matching and thread reads of
//! `ide_companion` (E423), held as the app holds them, with its outbox in a file that a relaunch reads again. What
//! the app does on UIKit and dispatch queues, the harness does in order on the test's thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use ide_companion::deliver::{Deliverer, Delivery, Failure};
use ide_companion::outbox::{Entry, Outbox, write_atomic};
use ide_companion::prompts::{Prompts, Sending, Shown};
use ide_companion::reading::{Reads, Tag};
use ide_companion::{Action, Command, Taken, ThreadCopy, ThreadRead, ThreadView};

/// What became of one prompt the user sent, as the harness saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Submission {
    pub(super) id: String,
    pub(super) text: String,
}

/// The app's state of one run; a relaunch starts a new one from the outbox's file.
pub(super) struct Phone {
    file: PathBuf,
    pub(super) outbox: Outbox,
    pub(super) deliverer: Deliverer,
    /// The prompts of the open thread screen.
    pub(super) prompts: Prompts,
    /// The open thread screen's session, its copy of the thread and the reads it tags (E417).
    pub(super) session: String,
    copy: ThreadCopy,
    pub(super) reads: Reads,
    /// The thread as the screen shows it, which a read never replaces with an older one (E419).
    pub(super) shown: Option<ThreadView>,
    /// The commands whose receipt the app looks for in iCloud, with when it gives up.
    pub(super) waits: Vec<(String, f64)>,
    /// The rests whose wait ended, which the virtual clock's timers send.
    pub(super) rested: (Sender<u64>, Receiver<u64>),
    /// Every answer the deliverer heard, in order, over all runs.
    pub(super) heard: Vec<(String, Delivery)>,
}

impl Phone {
    /// The app as launched at `now`, with the outbox of `file` and the thread screen of `session` open; the prompts
    /// that wait show on their rows as the outbox says (E413).
    pub(super) fn launch(file: PathBuf, session: &str, now: f64, heard: Vec<(String, Delivery)>) -> Phone {
        let outbox = Outbox::load(&file, now).unwrap_or_default();
        let mut prompts = Prompts::default();
        for entry in outbox.of_session(session) {
            let known = entry.known.as_ref().map(|known| known.iter().copied().collect());
            let shown = (entry.text(), entry.images.clone(), entry.command.sent);
            prompts.note(&entry.command.id, shown, known, Sending::restored(&entry, now));
        }
        Phone {
            file,
            outbox,
            deliverer: Deliverer::default(),
            prompts,
            session: session.to_owned(),
            copy: ThreadCopy::default(),
            reads: Reads::default(),
            shown: None,
            waits: Vec::new(),
            rested: mpsc::channel(),
            heard,
        }
    }

    /// Writes the outbox to its file, as the app's writer does before a prompt counts as on its way (E413).
    pub(super) fn persist(&self) {
        if let Err(error) = write_atomic(&self.file, &self.outbox.encode()) {
            panic!("the outbox was not written: {error}");
        }
    }

    /// The prompt `text` with the photos in `images` to the open thread as the screen sends it at `now`, as command
    /// `id`, kept in the outbox; the submission names it by the line it becomes.
    pub(super) fn submit(&mut self, id: &str, text: &str, images: Vec<PathBuf>, now: f64) -> Submission {
        let announced = (0..images.len())
            .map(|at| ide_companion::Image {
                name: None,
                media_type: "image/png".into(),
                field: ide_companion::image_field(at),
                data: None,
            })
            .collect();
        let action = Action::Prompt {
            session: self.session.clone(),
            text: text.to_owned(),
            images: announced,
        };
        let known = Prompts::known_in(self.shown.as_ref());
        let shown = crate::cloud::view::shown_user_text(text, images.len());
        self.prompts.note(id, (text, images.clone(), now), known, None);
        let command = Command {
            id: id.to_owned(),
            sent: now,
            action,
        };
        let entry = Entry {
            known: self.prompts.known(id),
            ..Entry::new(command, images)
        };
        match self.outbox.add(entry, now) {
            Ok(()) => self.persist(),
            Err(_) => self.prompts.failed(id, Sending::Failed("full".into())),
        }
        Submission {
            id: id.to_owned(),
            text: shown,
        }
    }

    /// Notes `answer` to prompt `id` in the outbox, the deliverer and the prompt's row; the rest that follows, if any,
    /// as its timer and wait.
    pub(super) fn answered(&mut self, id: &str, answer: Result<(), Failure>) -> Option<ide_companion::deliver::Rest> {
        let delivery = Delivery::of(answer);
        if delivery == Delivery::Delivered {
            self.outbox.remove(&[id.to_owned()]);
        } else if let Some(note) = delivery.note() {
            self.outbox.note(id, note);
        }
        self.persist();
        let rest = self.deliverer.answered(id, &delivery);
        self.prompts.hear(id, &delivery);
        self.heard.push((id.to_owned(), delivery));
        rest
    }

    /// The tag a read of the open thread carries now.
    pub(super) fn begin_read(&self) -> Tag {
        self.reads.begin(&self.session)
    }

    /// Takes in `read` of the thread, begun with `tag`, at `now`: one begun before the screen moved on is dropped
    /// (E417), an older revision than shown changes nothing (E419), and the prompts whose lines arrived leave the
    /// outbox. Panics where the shown history would lose lines.
    pub(super) fn take_read(&mut self, tag: &Tag, read: &ThreadRead, now: f64) -> Option<Taken> {
        if !self.reads.current(tag, &self.session) {
            return None;
        }
        let taken = self.copy.take(read);
        self.reads.ended(ide_companion::reading::Outcome::of(Some(&taken)));
        if let Taken::Changed(view) = &taken {
            let before = self.shown.as_ref().map_or(0, |shown| shown.lines.len());
            assert!(
                view.lines.len() >= before,
                "the history fell back from {before} to {} lines",
                view.lines.len()
            );
            let arrived = self.prompts.arrive(view, now);
            if self.outbox.remove(&arrived.commands) {
                self.persist();
            }
            self.shown = Some((**view).clone());
        }
        Some(taken)
    }

    /// The screen shows session `next` from now on: reads under way no longer count and the copy starts again.
    pub(super) fn rebind(&mut self, next: &str) {
        next.clone_into(&mut self.session);
        self.reads.rebound();
        self.copy = ThreadCopy::default();
        self.shown = None;
    }

    /// The rows of the prompts the thread does not show yet, by command id, at `now`.
    pub(super) fn rows(&self, now: f64) -> HashMap<String, Shown> {
        (self.prompts.shown(false, now).into_iter())
            .map(|shown| (shown.id.clone(), shown))
            .collect()
    }

    /// How many user lines with `text` the screen shows.
    pub(super) fn lines_with(&self, text: &str) -> usize {
        (self.shown.iter().flat_map(|view| &view.lines))
            .filter(|line| line.role == ide_companion::Role::User && line.text.trim() == text)
            .count()
    }
}

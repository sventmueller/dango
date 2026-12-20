//! The prompts a thread screen sent that the Mac has not shown in the thread yet: how far each got, and which thread
//! line is each once it arrives, matched by its command's id, and by its text only once the Mac said it has the prompt and
//! only against the lines it knew (E409, E415).

use std::collections::HashSet;
use std::path::PathBuf;

use crate::deliver::Delivery;
use crate::outbox::{Entry, Hold, Note};
use crate::{COMMAND_LIFETIME_MS, Line, Role, ThreadView, without_images};

/// How far a prompt the Mac has not taken over yet got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sending {
    /// On its way, or with the Mac and not in the thread yet.
    Pending,
    /// Not stored, or not answered in time, for the reason given; the Mac may still carry it out.
    Failed(String),
    /// The Mac or server refused it, for the reason given (E408).
    Refused(String),
    /// The Mac cannot say whether it took effect, so it goes again only under its id (E412).
    Unclear,
    /// It can no longer go under its id, for the reason given; its text goes back into the input field (E413).
    Unsent(Unsent),
    /// Taken by the Mac, which sends it once the request that waits is answered.
    Queued,
}

/// Why a prompt can no longer go under its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsent {
    /// The Mac would no longer take the command.
    Expired,
    /// A file of its images is gone.
    ImageGone,
    /// The Mac could not say whether it took effect before the command ran out.
    Unclear,
}

impl Sending {
    /// Whether a tap sends the prompt again.
    pub fn retries(&self) -> bool {
        matches!(self, Sending::Failed(_) | Sending::Refused(_) | Sending::Unclear)
    }

    /// Whether a tap puts the prompt back into the input field.
    pub fn recalls(&self) -> bool {
        matches!(self, Sending::Unsent(_))
    }

    /// How far prompt `entry`, read back from the outbox at `now`, got, `None` while it simply waits.
    pub fn restored(entry: &Entry, now: f64) -> Option<Sending> {
        match (&entry.note, entry.hold(now)) {
            (Some(Note::Refused(why) | Note::Closed(why)), _) => Some(Sending::Refused(why.clone())),
            (_, Some(Hold::ImageGone)) => Some(Sending::Unsent(Unsent::ImageGone)),
            (Some(Note::Unclear), _) => Some(Sending::Unclear),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct Prompt {
    /// The id of the command that sends it, which its line carries once the Mac has it (E409).
    id: String,
    text: String,
    images: Vec<PathBuf>,
    /// The user lines the thread had when it was sent, so an earlier message with the same text does not count;
    /// `None` where they were not known, so only the command's id counts (E415).
    known: Option<HashSet<u64>>,
    sent: f64,
    /// Why it did not get through: [`Sending::Failed`], [`Sending::Refused`], [`Sending::Unclear`] or
    /// [`Sending::Unsent`].
    failure: Option<Sending>,
    /// The Mac's receipt says it has it.
    delivered: bool,
}

impl Prompt {
    /// Whether thread line `line`, which no other prompt took, is this prompt's: by the command's id, and by the text
    /// only where the line carries no id and the Mac has the prompt, as someone else may have written the same.
    fn arrived_as(&self, line: &Line) -> bool {
        line.role == Role::User
            && match &line.command {
                Some(command) => *command == self.id,
                None => {
                    self.delivered
                        && self.known.as_ref().is_some_and(|known| !known.contains(&line.id))
                        && without_images(&line.text).trim() == self.text.trim()
                }
            }
    }

    /// How far it got at `now`, while requests are `open` or not.
    fn state(&self, open: bool, now: f64) -> Sending {
        let expired = !self.delivered && now - self.sent > COMMAND_LIFETIME_MS;
        match &self.failure {
            Some(Sending::Unclear) if expired => Sending::Unsent(Unsent::Unclear),
            Some(Sending::Failed(_)) | None if expired => Sending::Unsent(Unsent::Expired),
            Some(failure) => failure.clone(),
            None if open => Sending::Queued,
            None => Sending::Pending,
        }
    }

    /// Whether it is long past its receipt without its line arriving, as when a Mac reworded it and names no id.
    fn spent(&self, now: f64) -> bool {
        self.delivered && now - self.sent > COMMAND_LIFETIME_MS
    }
}

/// A prompt sent from here, as [`Prompts::sent`] gives it for sending again.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    pub text: String,
    pub images: Vec<PathBuf>,
    pub sent: f64,
    /// The Mac refused it, so it goes again as a new command rather than under its id.
    pub refused: bool,
}

/// What [`Prompts::arrive`] found arrived of the prompts sent from here.
#[derive(Debug, Default, PartialEq)]
pub struct Arrived {
    /// The image files of the prompts that arrived, by their commands' ids, which their lines show from now on.
    pub images: Vec<(String, Vec<PathBuf>)>,
    /// The ids of their commands, which need no sending again.
    pub commands: Vec<String>,
}

/// A prompt as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub id: String,
    pub text: String,
    pub images: Vec<PathBuf>,
    pub state: Sending,
}

/// What a tap on a prompt that did not get through does (E412, E413).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Retry {
    /// Nothing yet: the outbox's file was not read, and it may still hold the prompt under its id.
    Wait,
    /// It goes again under its id.
    Again,
    /// It can no longer go under its id, for this reason.
    Unsent(Unsent),
    /// It goes again as a new command.
    New,
}

/// What a tap on prompt `sent` does at `now`, with its entry `kept` in the outbox, if any, and whether the outbox's
/// file was `ready`.
pub fn retry(sent: &Sent, kept: Option<&Entry>, ready: bool, now: f64) -> Retry {
    if !ready && !sent.refused {
        return Retry::Wait;
    }
    match kept.filter(|_| !sent.refused).map(|entry| entry.hold(now)) {
        Some(None) => Retry::Again,
        Some(Some(Hold::Expired)) => Retry::Unsent(Unsent::Expired),
        Some(Some(Hold::ImageGone)) => Retry::Unsent(Unsent::ImageGone),
        None => Retry::New,
    }
}

/// The prompts of one thread screen that the thread does not show yet.
#[derive(Debug, Default)]
pub struct Prompts(Vec<Prompt>);

impl Prompts {
    /// The user lines of `view`, which a prompt sent now is matched against.
    pub fn known_in(view: Option<&ThreadView>) -> Option<HashSet<u64>> {
        view.map(|view| {
            (view.lines.iter())
                .filter(|l| l.role == Role::User)
                .map(|l| l.id)
                .collect()
        })
    }

    /// Notes prompt `id` with its text, images and time, the user lines `known` when it was sent and how far it got;
    /// one noted already stays.
    pub fn note(
        &mut self,
        id: &str,
        (text, images, sent): (&str, Vec<PathBuf>, f64),
        known: Option<HashSet<u64>>,
        failure: Option<Sending>,
    ) {
        if self.0.iter().any(|p| p.id == id) {
            return;
        }
        self.0.push(Prompt {
            id: id.to_owned(),
            text: text.to_owned(),
            images,
            known,
            sent,
            failure,
            delivered: false,
        });
    }

    /// Takes in thread `view` as read at `now`: the prompts whose lines it shows leave, as do those long past their
    /// receipt.
    pub fn arrive(&mut self, view: &ThreadView, now: f64) -> Arrived {
        let mut taken = HashSet::new();
        let mut done = Arrived::default();
        // Matches by id go first, so a prompt matched by its text never takes the line of another's id.
        for by_id in [true, false] {
            self.0.retain_mut(|prompt| {
                let arrived = (view.lines.iter())
                    .filter(|l| l.command.is_some() == by_id && !taken.contains(&l.id))
                    .find(|l| prompt.arrived_as(l));
                let Some(line) = arrived else { return true };
                taken.insert(line.id);
                if !prompt.images.is_empty() {
                    done.images
                        .push((prompt.id.clone(), std::mem::take(&mut prompt.images)));
                }
                done.commands.push(prompt.id.clone());
                false
            });
        }
        self.0.retain(|prompt| !prompt.spent(now));
        done
    }

    /// The prompts' rows at `now`, while requests are `open` or not.
    pub fn shown(&self, open: bool, now: f64) -> Vec<Shown> {
        (self.0.iter().filter(|p| !p.spent(now)))
            .map(|p| Shown {
                id: p.id.clone(),
                text: p.text.clone(),
                images: p.images.clone(),
                state: p.state(open, now),
            })
            .collect()
    }

    /// The user lines prompt `id` was sent against, sorted for the outbox; `None` where they were not known (E415).
    pub fn known(&self, id: &str) -> Option<Vec<u64>> {
        let prompt = self.0.iter().find(|p| p.id == id)?;
        let mut known: Vec<u64> = prompt.known.as_ref()?.iter().copied().collect();
        known.sort_unstable();
        Some(known)
    }

    fn sent_as(&mut self, id: &str) -> Option<&mut Prompt> {
        self.0.iter_mut().find(|p| p.id == id)
    }

    /// Notes the Mac's receipt for prompt `id`.
    pub fn delivered(&mut self, id: &str) {
        if let Some(prompt) = self.sent_as(id) {
            prompt.delivered = true;
            prompt.failure = None;
        }
    }

    /// Notes that prompt `id` did not get through, as [`Sending::Failed`] or [`Sending::Refused`].
    pub fn failed(&mut self, id: &str, failure: Sending) {
        if let Some(prompt) = self.sent_as(id) {
            prompt.failure = Some(failure);
        }
    }

    /// Prompt `id` goes again under its id, and waits as if just sent.
    pub fn resending(&mut self, id: &str) {
        if let Some(prompt) = self.sent_as(id) {
            prompt.failure = None;
        }
    }

    /// Notes on prompt `id` what the deliverer heard of it; whether it is one of these.
    pub fn hear(&mut self, id: &str, delivery: &Delivery) -> bool {
        if self.sent(id).is_none() {
            return false;
        }
        match delivery {
            Delivery::Sending => self.resending(id),
            Delivery::Delivered => self.delivered(id),
            Delivery::Refused(why) => self.failed(id, Sending::Refused(why.clone())),
            Delivery::Unclear => self.failed(id, Sending::Unclear),
            Delivery::Lost(why) => self.failed(id, Sending::Failed(why.clone())),
        }
        true
    }

    /// Prompt `id` as sent, for sending it again.
    pub fn sent(&self, id: &str) -> Option<Sent> {
        let prompt = self.0.iter().find(|p| p.id == id)?;
        Some(Sent {
            text: prompt.text.clone(),
            images: prompt.images.clone(),
            sent: prompt.sent,
            refused: matches!(prompt.failure, Some(Sending::Refused(_))),
        })
    }

    /// Drops prompt `id`, which goes again as another command.
    pub fn forget(&mut self, id: &str) {
        self.0.retain(|p| p.id != id);
    }

    /// Whether one of them is on its way and not failed, so the thread is worth reading again soon.
    pub fn waiting(&self) -> bool {
        self.0.iter().any(|p| p.failure.is_none())
    }
}

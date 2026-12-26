//! The next message as the user writes it: the images attached, whether it is dictated, and what the bar's button does
//! with it.

use std::path::PathBuf;

use ide_companion::MAX_IMAGES;
use splat_i18n::{t, tf};

use crate::feed::Feed;

/// An image attached to the next prompt: its JPEG file, its name if it had one, and its thumbnail.
#[derive(Debug)]
pub(crate) struct Picked<T> {
    pub(crate) path: PathBuf,
    pub(crate) name: Option<String>,
    pub(crate) thumb: T,
}

/// The images' files belong to the draft until it is sent.
#[derive(Debug)]
pub(crate) struct Draft<T> {
    images: Vec<Picked<T>>,
    /// How many images did not make it into the draft since the user was last told.
    lost: usize,
    /// The microphone records or its text is on the way, so sending takes it along.
    pub(crate) dictating: bool,
}

/// What the bar's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Primary {
    Nothing,
    /// Answers the request that waits with what is typed.
    Answer,
    Prompt,
    Stop,
}

/// What the bar holds when it is drawn.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Held {
    /// Something is typed, blanks included.
    pub(crate) typed: bool,
    /// What is typed is more than blanks.
    pub(crate) words: bool,
    /// The user types.
    pub(crate) focused: bool,
    pub(crate) pictures: usize,
    pub(crate) dictating: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    /// The button stops the agent rather than sends.
    pub(crate) stop: bool,
    pub(crate) enabled: bool,
    /// Another image can be attached.
    pub(crate) attaches: bool,
    /// The field is open into a card.
    pub(crate) open: bool,
}

impl Held {
    pub(crate) fn look(self, works: bool, stopping: bool, takes: bool) -> Look {
        let empty = !self.words && self.pictures == 0 && !self.dictating;
        let stop = empty && works;
        Look {
            stop,
            enabled: takes && if stop { !stopping } else { !empty },
            attaches: takes && room(self.pictures) > 0,
            open: self.focused || self.typed || self.pictures > 0,
        }
    }
}

/// How many more images a prompt with `count` takes.
fn room(count: usize) -> usize {
    MAX_IMAGES.saturating_sub(count)
}

impl<T> Default for Draft<T> {
    fn default() -> Self {
        Self {
            images: Vec::new(),
            lost: 0,
            dictating: false,
        }
    }
}

impl<T> Draft<T> {
    /// How many more images it takes.
    pub(crate) fn room(&self) -> usize {
        room(self.images.len())
    }

    /// Attaches `picked`, or deletes its file and counts it as lost when the draft is full.
    pub(crate) fn attach(&mut self, picked: Picked<T>) {
        if self.room() == 0 {
            let _ = std::fs::remove_file(picked.path);
            self.lost += 1;
        } else {
            self.images.push(picked);
        }
    }

    /// `count` images could not be attached.
    pub(crate) fn lose(&mut self, count: usize) {
        self.lost += count;
    }

    /// The title and the text that tell the user of the images lost since the last time; `None` for none.
    pub(crate) fn take_lost(&mut self) -> Option<(String, String)> {
        let title = match std::mem::take(&mut self.lost) {
            0 => return None,
            1 => t("Bild nicht angehängt").to_owned(),
            n => tf("{} Bilder nicht angehängt", &[&n.to_string()]),
        };
        let why = if self.room() == 0 {
            tf("Eine Nachricht nimmt höchstens {} Bilder.", &[&MAX_IMAGES.to_string()])
        } else {
            t("Das iPhone konnte es nicht lesen oder nicht sichern. Hänge es noch einmal an.").to_owned()
        };
        Some((title, why))
    }

    /// Takes image `at` out again and deletes its file.
    pub(crate) fn detach(&mut self, at: usize) {
        if at < self.images.len() {
            let _ = std::fs::remove_file(self.images.remove(at).path);
        }
    }

    /// The images, whose files are the taker's from now on.
    pub(crate) fn take(&mut self) -> Vec<Picked<T>> {
        std::mem::take(&mut self.images)
    }

    pub(crate) fn thumbs(&self) -> impl Iterator<Item = &T> {
        self.images.iter().map(|picked| &picked.thumb)
    }

    pub(crate) fn primary(&self, text: &str, feed: &Feed) -> Primary {
        if self.images.is_empty() && !text.trim().is_empty() && feed.typed_answer().is_some() {
            Primary::Answer
        } else if !text.is_empty() || !self.images.is_empty() {
            Primary::Prompt
        } else if !self.dictating && feed.working() {
            Primary::Stop
        } else {
            Primary::Nothing
        }
    }
}

impl<T> Drop for Draft<T> {
    fn drop(&mut self) {
        for picked in self.images.drain(..) {
            let _ = std::fs::remove_file(picked.path);
        }
    }
}

/// `typed` with dictated `text` after it, a blank apart.
pub(crate) fn dictated(typed: &str, text: &str) -> String {
    joined(typed, " ", text)
}

/// `typed` with the `text` of a prompt that comes back below it.
pub(crate) fn recalled(typed: &str, text: &str) -> String {
    joined(typed, "\n", text)
}

fn joined(typed: &str, between: &str, text: &str) -> String {
    let between = if typed.is_empty() || text.is_empty() {
        ""
    } else {
        between
    };
    format!("{typed}{between}{text}")
}

#[cfg(test)]
mod tests {
    use ide_companion::{RequestKind, Status};

    use super::super::samples::{Folder, feed, request, view};
    use super::*;

    fn picked(path: PathBuf) -> Picked<()> {
        Picked {
            path,
            name: None,
            thumb: (),
        }
    }

    #[test]
    fn a_draft_holds_only_so_many_images_and_leaves_no_file_behind() {
        let folder = Folder::new("draft");
        let files: Vec<PathBuf> = (0..=MAX_IMAGES).map(|n| folder.file(&n.to_string())).collect();
        let mut draft = Draft::default();
        for file in &files {
            draft.attach(picked(file.clone()));
        }
        assert_eq!((draft.room(), draft.thumbs().count()), (0, MAX_IMAGES));
        assert!(!files[MAX_IMAGES].exists(), "the one too many goes");
        draft.detach(0);
        draft.detach(MAX_IMAGES);
        assert!(!files[0].exists() && files[1].exists());
        assert_eq!(draft.room(), 1);
        drop(draft);
        assert!(files.iter().all(|file| !file.exists()));
    }

    #[test]
    fn the_user_learns_once_of_the_images_that_are_not_in_the_draft() {
        let folder = Folder::new("draft-lost");
        let mut draft = Draft::default();
        assert_eq!(draft.take_lost(), None);
        draft.lose(1);
        let (title, unreadable) = draft.take_lost().expect("one is lost");
        assert_eq!(title, t("Bild nicht angehängt"));
        assert_eq!(draft.take_lost(), None, "told already");
        for n in 0..MAX_IMAGES + 2 {
            draft.attach(picked(folder.file(&n.to_string())));
        }
        let (title, full) = draft.take_lost().expect("two too many");
        assert_eq!(title, tf("{} Bilder nicht angehängt", &["2"]));
        assert_ne!(full, unreadable);
    }

    #[test]
    fn images_taken_for_sending_keep_their_files() {
        let folder = Folder::new("draft-sent");
        let file = folder.file("a");
        let mut draft = Draft::default();
        draft.attach(picked(file.clone()));
        assert_eq!(draft.take().len(), 1);
        drop(draft);
        assert!(file.exists());
    }

    #[test]
    fn the_button_answers_sends_or_stops() {
        let folder = Folder::new("draft-primary");
        let mut draft = Draft::default();
        let idle = feed(view(Status::Idle, Vec::new()));
        let works = feed(view(Status::Running, Vec::new()));
        let asks = feed(view(Status::Waiting, vec![request(1, RequestKind::Permission)]));
        assert_eq!(draft.primary("", &idle), Primary::Nothing);
        assert_eq!(draft.primary("", &works), Primary::Stop);
        assert_eq!(draft.primary("Go on", &works), Primary::Prompt);
        assert_eq!(draft.primary("No, because", &asks), Primary::Answer);
        assert_eq!(draft.primary("", &asks), Primary::Stop);
        draft.dictating = true;
        assert_eq!(
            draft.primary("", &works),
            Primary::Nothing,
            "its text is still on the way"
        );
        draft.attach(picked(folder.file("a")));
        assert_eq!(
            draft.primary("See this", &asks),
            Primary::Prompt,
            "an answer carries no images"
        );
    }

    #[test]
    fn the_bar_offers_stop_only_while_there_is_nothing_to_send() {
        let look = |held: Held, works, stopping| held.look(works, stopping, true);
        let empty = Held::default();
        let rest = look(empty, false, false);
        assert!(!rest.stop && !rest.enabled && rest.attaches && !rest.open);
        let works = look(empty, true, false);
        assert!(works.stop && works.enabled);
        assert!(!look(empty, true, true).enabled, "one stop is enough");
        let words = Held {
            typed: true,
            words: true,
            ..empty
        };
        let typed = look(words, true, true);
        assert!(!typed.stop && typed.enabled && typed.open);
        let blanks = Held { typed: true, ..empty };
        let blanks = look(blanks, false, false);
        assert!(blanks.open && !blanks.enabled);
        let full = Held {
            pictures: MAX_IMAGES,
            ..empty
        };
        let full = look(full, false, false);
        assert!(full.enabled && full.open && !full.attaches);
        let dictates = Held {
            dictating: true,
            ..empty
        };
        assert!(look(dictates, true, false).enabled && !look(dictates, true, false).stop);
        let closed = words.look(false, false, false);
        assert!(!closed.enabled && !closed.attaches, "a closed tab takes nothing");
    }

    #[test]
    fn text_that_comes_in_joins_what_is_typed() {
        assert_eq!(dictated("", "Hello"), "Hello");
        assert_eq!(dictated("Well,", "hello"), "Well, hello");
        assert_eq!(dictated("Well,", ""), "Well,");
        assert_eq!(recalled("New", "Old"), "New\nOld");
        assert_eq!(recalled("New", ""), "New");
    }
}

//! The title of a terminal: what its program set, and when the app hears of it.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use splat_i18n::{t, tf};

use crate::pace::{Due, Pace};

/// The tab takes a new title at most this often, as a spinner in a program's title changes it on every frame.
const GAP: Duration = Duration::from_millis(250);

/// The most characters of a program's title that the tab and VoiceOver get, far more than either shows; a title of
/// megabytes would otherwise be laid out whole by AppKit on every change.
const LONGEST: usize = 1024;

#[derive(Default)]
pub(crate) struct Title {
    set: RefCell<Option<String>>,
    /// The title the app was told last, empty for none; `None` before it was told any.
    told: RefCell<Option<String>>,
    pace: Pace,
}

/// What the app hears of the title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Telling {
    /// It knows the title, or hears of it later anyway.
    Nothing,
    Now(Option<String>),
    /// Ask again after this wait, once `waited`.
    Later(Duration),
}

impl Title {
    pub(crate) fn get(&self) -> Option<String> {
        self.set.borrow().clone()
    }

    /// The program set `title`, which is none where it holds only spaces.
    pub(crate) fn set(&self, title: Option<String>) {
        *self.set.borrow_mut() = shown(title);
    }

    /// What the app hears at `now`.
    pub(crate) fn tell(&self, now: Instant) -> Telling {
        let title = self.get();
        let shown = title.clone().unwrap_or_default();
        if self.told.borrow().as_deref() == Some(shown.as_str()) {
            return Telling::Nothing;
        }
        match self.pace.ask(now, GAP) {
            Due::Now => {
                *self.told.borrow_mut() = Some(shown);
                Telling::Now(title)
            }
            Due::After(wait) => Telling::Later(wait),
            Due::Pending => Telling::Nothing,
        }
    }

    /// The wait [`Telling::Later`] asked for is over.
    pub(crate) fn waited(&self) {
        self.pace.waited();
    }

    /// What VoiceOver calls the terminal.
    pub(crate) fn label(&self) -> String {
        match self.set.borrow().as_deref() {
            Some(title) => tf("Terminal: {}", &[title]),
            None => t("Terminal").to_string(),
        }
    }
}

/// `title` if it holds more than spaces, up to its `LONGEST`-th character.
fn shown(title: Option<String>) -> Option<String> {
    title.filter(|t| !t.trim().is_empty()).map(|mut title| {
        if let Some((cut, _)) = title.char_indices().nth(LONGEST) {
            title.truncate(cut);
        }
        title
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_hears_of_each_title_once_and_of_quick_changes_only_the_last() {
        let title = Title::default();
        let now = Instant::now();
        let ms = Duration::from_millis;
        title.set(Some("vim".into()));
        assert_eq!(title.tell(now), Telling::Now(Some("vim".into())));
        assert_eq!(title.tell(now + ms(10)), Telling::Nothing, "it knows that one");
        title.set(Some("a".into()));
        assert_eq!(title.tell(now + ms(50)), Telling::Later(ms(200)));
        title.set(Some("b".into()));
        assert_eq!(title.tell(now + ms(100)), Telling::Nothing);
        title.waited();
        assert_eq!(title.tell(now + ms(250)), Telling::Now(Some("b".into())));
        title.set(None);
        assert_eq!(title.tell(now + ms(600)), Telling::Now(None));
    }

    #[test]
    fn a_title_of_megabytes_is_cut_after_its_first_characters() {
        let cut = shown(Some("ä".repeat(2_000_000))).unwrap();
        assert_eq!(cut.chars().count(), LONGEST);
        assert!(cut.chars().all(|c| c == 'ä'));
        let fits = "x".repeat(LONGEST);
        assert_eq!(shown(Some(fits.clone())), Some(fits));
    }

    #[test]
    fn a_blank_title_is_no_title() {
        let title = Title::default();
        assert_eq!(title.label(), t("Terminal"));
        title.set(Some("vim".into()));
        assert_eq!(title.label(), tf("Terminal: {}", &["vim"]));
        title.set(Some("  ".into()));
        assert_eq!(title.get(), None);
    }
}

//! What the screens that read something from a Mac on demand do with its answer, without UIKit.

use ide_companion::deliver::Failure;
use ide_companion::{Detail, FileText};
use splat_i18n::t;

/// Counts a screen's readings, so an older one answering late does not replace what a newer one brought.
#[derive(Debug, Default)]
pub(crate) struct Readings(u64);

impl Readings {
    /// The number of a reading that starts now, for [`Readings::newest`] once it answers.
    pub(crate) fn start(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    /// Whether reading `number` is the last one started.
    pub(crate) fn newest(&self, number: u64) -> bool {
        self.0 == number
    }
}

/// Why `found` shows nothing on a screen that asked for something else: the Mac's reason, or that a Mac of another
/// version answered with what this app does not know.
pub(crate) fn unusable(found: Result<Detail, Failure>) -> String {
    match found {
        Ok(_) => t("Die Antwort des Macs ließ sich nicht lesen.").to_owned(),
        Err(why) => why.into_reason(),
    }
}

/// A text typed in the writing sheet and how it goes out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Writing {
    /// What the field starts with.
    pub(crate) start: String,
    /// The file's text, when a file is changed as code.
    pub(crate) file: Option<String>,
}

impl Writing {
    pub(crate) fn code(&self) -> bool {
        self.file.is_some()
    }

    /// `typed` as it goes out, a file's text as typed and other texts trimmed; `None` while there is nothing to send:
    /// an unchanged file or an empty text.
    pub(crate) fn out(&self, typed: &str) -> Option<String> {
        let (text, ready) = match &self.file {
            Some(file) => (typed, typed != file),
            None => (typed.trim(), !typed.trim().is_empty()),
        };
        ready.then(|| text.to_owned())
    }
}

/// A file's new text the Mac did not save, for the next try.
#[derive(Debug, Default)]
pub(crate) struct Unsaved(Option<(String, String)>);

impl Unsaved {
    /// The Mac answered whether it saved `text` in place of revision `revision`.
    pub(crate) fn answered(&mut self, text: String, revision: String, saved: bool) {
        self.0 = (!saved).then_some((text, revision));
    }

    /// What the sheet that changes `file` starts with and what it says above the field: the user's own text after a
    /// refusal, with a warning once the file is no longer the one they changed.
    pub(crate) fn edit(&self, file: &FileText) -> (Writing, &'static str) {
        let plain = t("Sichern ersetzt die Datei im Projekt.");
        let (start, hint) = match &self.0 {
            Some((text, revision)) if file.revision.as_ref() == Some(revision) => (text, plain),
            Some((text, _)) => (
                text,
                t("Die Datei hat sich seit deiner Änderung geändert. Sichern ersetzt sie durch deinen Text."),
            ),
            None => (&file.text, plain),
        };
        let writing = Writing {
            start: start.clone(),
            file: Some(file.text.clone()),
        };
        (writing, hint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_reading_counts() {
        let mut readings = Readings::default();
        let first = readings.start();
        assert!(readings.newest(first));
        let second = readings.start();
        assert!(!readings.newest(first));
        assert!(readings.newest(second));
    }

    #[test]
    fn a_refusal_keeps_its_words_and_an_unknown_answer_gets_some() {
        assert_eq!(unusable(Err(Failure::Lost("offline".into()))), "offline");
        assert!(!unusable(Ok(Detail::Busy(Vec::new()))).is_empty());
    }

    #[test]
    fn a_text_goes_out_trimmed_and_a_file_as_typed_once_it_changed() {
        let text = Writing::default();
        assert_eq!(text.out("  \n"), None);
        assert_eq!(text.out(" do it \n").as_deref(), Some("do it"));
        let file = Writing {
            start: "a\n".into(),
            file: Some("a\n".into()),
        };
        assert!(file.code() && !text.code());
        assert_eq!(file.out("a\n"), None);
        assert_eq!(file.out(" a\n\n").as_deref(), Some(" a\n\n"));
        assert_eq!(file.out("").as_deref(), Some(""));
    }

    #[test]
    fn a_refused_text_is_there_again_and_warns_once_the_file_changed() {
        let file = |text: &str, revision: &str| FileText {
            text: text.into(),
            revision: Some(revision.into()),
            ..FileText::default()
        };
        let mut unsaved = Unsaved::default();
        let (writing, plain) = unsaved.edit(&file("old", "r1"));
        assert_eq!((writing.start.as_str(), writing.out("old")), ("old", None));
        unsaved.answered("mine".into(), "r1".into(), false);
        let (writing, hint) = unsaved.edit(&file("old", "r1"));
        assert_eq!((writing.start.as_str(), hint), ("mine", plain));
        assert_eq!(writing.out("mine").as_deref(), Some("mine"));
        let (writing, hint) = unsaved.edit(&file("theirs", "r2"));
        assert_eq!(writing.start, "mine");
        assert_ne!(hint, plain);
        unsaved.answered("mine".into(), "r2".into(), true);
        assert_eq!(unsaved.edit(&file("mine", "r3")).0.start, "mine");
        assert_eq!(unsaved.edit(&file("later", "r4")).0.start, "later");
    }
}

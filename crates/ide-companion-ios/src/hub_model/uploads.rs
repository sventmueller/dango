//! The files the user attaches to their next words in the central workspace. They go straight to the server, as the
//! outbox carries text alone, and stay in the field until it has them.

use ide_central::wire::{Call, SAID_BYTES, SAID_FILES, SaidFile};
use splat_i18n::{t, tf};

/// Why a file does not go along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unattached {
    TooMany,
    TooLarge,
    /// The iPhone could not read the photo.
    NoPhoto,
    /// The iPhone could not read the file.
    Unread,
}

impl Unattached {
    pub(crate) fn words(self) -> String {
        match self {
            Unattached::TooMany => {
                let most = SAID_FILES.to_string();
                return tf("Eine Nachricht nimmt höchstens {} Dateien.", &[&most]);
            }
            Unattached::TooLarge => t("Alle Anhänge zusammen dürfen höchstens 18 MB groß sein."),
            Unattached::NoPhoto => t("Das Foto ließ sich nicht lesen."),
            Unattached::Unread => t("Die Datei ließ sich nicht lesen."),
        }
        .to_owned()
    }
}

/// A file as it was picked, with its picture where it is one.
#[derive(Debug)]
pub(crate) struct Upload<T> {
    pub(crate) name: String,
    pub(crate) bytes: u64,
    /// In Base64.
    pub(crate) content: String,
    pub(crate) thumb: Option<T>,
}

#[derive(Debug)]
pub(crate) struct Uploads<T> {
    files: Vec<Upload<T>>,
    /// The id and the text of the last attempt, which goes again under its id while nothing about it changed.
    tried: Option<(String, String)>,
}

impl<T> Default for Uploads<T> {
    fn default() -> Uploads<T> {
        Uploads {
            files: Vec::new(),
            tried: None,
        }
    }
}

impl<T> Uploads<T> {
    pub(crate) fn files(&self) -> &[Upload<T>] {
        &self.files
    }

    /// How many more files it takes.
    pub(crate) fn room(&self) -> usize {
        SAID_FILES.saturating_sub(self.files.len())
    }

    /// Attaches `file`, or says why it does not go along.
    pub(crate) fn attach(&mut self, file: Upload<T>) -> Result<(), Unattached> {
        if self.room() == 0 {
            return Err(Unattached::TooMany);
        }
        let taken: u64 = self.files.iter().map(|file| file.bytes).sum();
        if taken + file.bytes > SAID_BYTES {
            return Err(Unattached::TooLarge);
        }
        self.files.push(file);
        self.tried = None;
        Ok(())
    }

    pub(crate) fn detach(&mut self, at: usize) {
        if at < self.files.len() {
            self.files.remove(at);
            self.tried = None;
        }
    }

    /// The call that says `text` with the files. An attempt nobody knows the end of goes again under the id it had, so
    /// the server counts it once; a new one gets `id`.
    pub(crate) fn say(&mut self, text: &str, id: impl FnOnce() -> String) -> Call {
        let known = self.tried.take().filter(|(_, tried)| tried == text);
        let (once, text) = known.unwrap_or_else(|| (id(), text.to_owned()));
        self.tried = Some((once.clone(), text.clone()));
        let file = |file: &Upload<T>| SaidFile {
            name: file.name.clone(),
            content: file.content.clone(),
        };
        Call::Say {
            once,
            text,
            project: None,
            spoken: false,
            files: self.files.iter().map(file).collect(),
        }
    }

    /// The server has them.
    pub(crate) fn clear(&mut self) {
        *self = Uploads::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(bytes: u64) -> Upload<()> {
        Upload {
            name: "a.txt".into(),
            bytes,
            content: "YQ==".into(),
            thumb: None,
        }
    }

    fn once(call: &Call) -> (String, usize) {
        match call {
            Call::Say { once, files, .. } => (once.clone(), files.len()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn no_more_goes_along_than_the_server_takes() {
        let mut uploads = Uploads::default();
        uploads.attach(file(SAID_BYTES)).expect("just as much");
        assert_eq!(uploads.attach(file(1)), Err(Unattached::TooLarge));
        uploads.detach(0);
        for _ in 0..SAID_FILES {
            uploads.attach(file(1)).expect("room");
        }
        assert_eq!(uploads.room(), 0);
        assert_eq!(uploads.attach(file(1)), Err(Unattached::TooMany));
    }

    #[test]
    fn an_attempt_repeats_under_its_id_until_something_changes() {
        let mut uploads = Uploads::default();
        uploads.attach(file(1)).expect("room");
        assert_eq!(once(&uploads.say("Look", || "1".into())), ("1".into(), 1));
        assert_eq!(once(&uploads.say("Look", || "2".into())), ("1".into(), 1));
        assert_eq!(once(&uploads.say("Look here", || "3".into())), ("3".into(), 1));
        uploads.attach(file(1)).expect("room");
        assert_eq!(once(&uploads.say("Look here", || "4".into())), ("4".into(), 2));
        uploads.clear();
        assert_eq!(once(&uploads.say("Look here", || "5".into())), ("5".into(), 0));
    }
}

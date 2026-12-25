//! What an extension asks the user for (E551): the rights in plain words, and which of them wait in its one dialog.

use std::collections::BTreeMap;

use ide_extension_host::{Decision, Request, Right};
use ide_extensions::ExtensionId;
use splat_i18n::{t, tf};

/// The most characters of a name that an extension gave are shown.
const LONGEST_NAME: usize = 300;

/// `right` as the user reads it.
pub(crate) fn words(right: &Right) -> String {
    match right {
        Right::Host(host) => tf("Von {} laden", &[&plain(host)]),
        Right::Npm(package) => tf("Das npm-Paket {} installieren", &[&plain(package)]),
        Right::Program(program) => tf("Das Programm {} starten", &[&plain(program)]),
        Right::OwnPrograms => t("Programme starten, die sie geladen hat").to_owned(),
    }
}

/// `right` with what the user decided.
pub(crate) fn decided(right: &Right, decision: Decision) -> String {
    match decision {
        Decision::Allowed => tf("Erlaubt: {}", &[&words(right)]),
        Decision::Refused => tf("Abgelehnt: {}", &[&words(right)]),
    }
}

/// The list of `rights` in the dialog.
pub(crate) fn list(rights: &[Right]) -> String {
    let lines: Vec<String> = rights.iter().map(|right| format!("• {}", words(right))).collect();
    lines.join("\n")
}

/// `name`, which an extension chose, without what could make it read as something else.
fn plain(name: &str) -> String {
    let misleads = |c: char| {
        c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
    };
    let mut shown: String = name.chars().filter(|c| !misleads(*c)).take(LONGEST_NAME).collect();
    if name.chars().count() > LONGEST_NAME {
        shown.push('…');
    }
    shown
}

/// What a request changes about the dialog of its extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Nothing,
    /// A dialog with these rights opens.
    Open(Vec<Right>),
    /// The open one lists these; whether there are new ones among them.
    Change(Vec<Right>, bool),
    Close,
}

/// The rights the open dialogs list, by extension.
#[derive(Debug, Default)]
pub(crate) struct Questions {
    open: BTreeMap<ExtensionId, Vec<Right>>,
    /// Those just answered, which a request made before the answer arrived still names.
    answered: BTreeMap<ExtensionId, Vec<Right>>,
}

impl Questions {
    /// `request` names all its extension waits for now.
    pub(crate) fn take(&mut self, request: Request) -> Step {
        let Request { extension, mut rights } = request;
        if let Some(answered) = self.answered.get_mut(&extension) {
            answered.retain(|right| rights.contains(right));
            rights.retain(|right| !answered.contains(right));
        }
        if rights.is_empty() {
            return match self.open.remove(&extension) {
                Some(_) => Step::Close,
                None => Step::Nothing,
            };
        }
        match self.open.insert(extension, rights.clone()) {
            None => Step::Open(rights),
            Some(before) if before == rights => Step::Nothing,
            Some(before) => {
                let grew = rights.iter().any(|right| !before.contains(right));
                Step::Change(rights, grew)
            }
        }
    }

    /// The user answered the dialog of `extension` or closed it: the rights it listed.
    pub(crate) fn answer(&mut self, extension: &ExtensionId) -> Vec<Right> {
        let rights = self.open.remove(extension).unwrap_or_default();
        self.answered.insert(extension.clone(), rights.clone());
        rights
    }

    pub(crate) fn is_open(&self, extension: &str) -> bool {
        self.open.keys().any(|id| id.as_str() == extension)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(rights: &[Right]) -> Request {
        Request {
            extension: birch(),
            rights: rights.to_vec(),
        }
    }

    fn birch() -> ExtensionId {
        ExtensionId::new("birch").unwrap()
    }

    fn host() -> Right {
        Right::Host("a.example".into())
    }

    #[test]
    fn a_dialog_opens_once_grows_shrinks_and_closes_with_what_waits() {
        let mut questions = Questions::default();
        let npm = Right::Npm("server".into());
        assert_eq!(questions.take(asked(&[])), Step::Nothing);
        assert_eq!(questions.take(asked(&[host()])), Step::Open(vec![host()]));
        assert!(questions.is_open("birch"));
        assert_eq!(questions.take(asked(&[host()])), Step::Nothing);
        let both = [host(), npm.clone()];
        assert_eq!(questions.take(asked(&both)), Step::Change(both.to_vec(), true));
        assert_eq!(
            questions.take(asked(&both[1..])),
            Step::Change(vec![npm.clone()], false)
        );
        assert_eq!(questions.take(asked(&[])), Step::Close);
        assert!(!questions.is_open("birch"));
    }

    #[test]
    fn what_was_just_answered_is_not_asked_again_until_the_answer_took_effect() {
        let mut questions = Questions::default();
        questions.take(asked(&[host()]));
        assert_eq!(questions.answer(&birch()), [host()]);
        let late = [host(), Right::OwnPrograms];
        assert_eq!(questions.take(asked(&late)), Step::Open(vec![Right::OwnPrograms]));
        assert_eq!(questions.take(asked(&[Right::OwnPrograms])), Step::Nothing);
        assert_eq!(questions.answer(&birch()), [Right::OwnPrograms]);
        assert_eq!(questions.take(asked(&[])), Step::Nothing);
        assert_eq!(
            questions.take(asked(&[host()])),
            Step::Open(vec![host()]),
            "a new use asks again"
        );
    }

    #[test]
    fn every_right_has_words_that_name_what_it_is_for() {
        let rights = [
            host(),
            Right::Npm("@x/y".into()),
            Right::Program("java".into()),
            Right::OwnPrograms,
        ];
        let list = list(&rights);
        assert_eq!(list.lines().count(), rights.len());
        for name in ["a.example", "@x/y", "java"] {
            assert!(list.contains(name), "{list}");
        }
        let refused = decided(&rights[2], Decision::Refused);
        assert!(refused.contains("java") && refused != decided(&rights[2], Decision::Allowed));
    }

    #[test]
    fn a_name_cannot_pose_as_a_line_of_its_own() {
        let right = Right::Program("a\n• b\u{202e}c".into());
        assert_eq!(list(std::slice::from_ref(&right)).lines().count(), 1);
        assert!(!words(&right).contains('\u{202e}'));
        assert!(words(&Right::Npm("x".repeat(1000))).chars().count() < 400);
    }
}

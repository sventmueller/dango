//! The form for the OpenAI key: its sections, what each says, and what a try to save or delete the key does to it.

use splat_i18n::{t, tf};

/// Why the keychain did not give, keep or delete the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The status the system answered with.
    Status(i32),
    /// It holds something that is no text.
    NotText,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Status(status) => write!(f, "keychain status {status}"),
            Refused::NotText => f.write_str("the key is not a text"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    /// The field for a new key.
    Field,
    /// The way to OpenAI's page for keys.
    Create,
    Delete,
}

#[derive(Debug)]
pub(crate) struct KeyForm {
    stored: bool,
    /// Why the keychain refused the last read or change.
    refused: Option<Refused>,
}

impl KeyForm {
    /// The form over the key `found` in the keychain.
    pub(crate) fn new(found: Result<Option<String>, Refused>) -> KeyForm {
        KeyForm {
            stored: matches!(found, Ok(Some(_))),
            refused: found.err(),
        }
    }

    /// The sections; the key can be deleted only while there is one, or where the keychain does not say.
    pub(crate) fn sections(&self) -> &'static [Section] {
        if self.stored || self.refused.is_some() {
            &[Section::Field, Section::Create, Section::Delete]
        } else {
            &[Section::Field, Section::Create]
        }
    }

    /// The key in what was `typed`; `None` for none.
    pub(crate) fn typed(typed: &str) -> Option<&str> {
        Some(typed.trim()).filter(|key| !key.is_empty())
    }

    /// Takes in that the key was deleted, or why not.
    pub(crate) fn deleted(&mut self, done: Result<(), Refused>) {
        match done {
            Ok(()) => *self = KeyForm::new(Ok(None)),
            Err(why) => self.refused = Some(why),
        }
    }

    /// Takes in why a key was not saved, with what the keychain holds since, as the old one goes before the new one
    /// comes.
    pub(crate) fn not_saved(&mut self, why: Refused, found: Result<Option<String>, Refused>) {
        *self = KeyForm::new(found);
        self.refused = Some(why);
    }

    /// What `section` says below its row; `cost` is what the last conversation cost in US cents.
    pub(crate) fn footer(&self, section: Section, cost: Option<String>) -> Option<String> {
        match section {
            Section::Field => {
                let state = match &self.refused {
                    Some(why) => format!("{} {why}", t("Der Schlüsselbund lehnte ab:")),
                    None if self.stored => t("Ein Schlüssel ist gespeichert. Ein neuer ersetzt ihn.").to_owned(),
                    None => t("Noch kein Schlüssel gespeichert.").to_owned(),
                };
                let steps = t(
                    "Melde dich bei OpenAI an, erstelle unter „API keys“ einen neuen Schlüssel, kopiere ihn und füge ihn \
                     hier ein. Er beginnt mit „sk-“.",
                );
                Some(format!("{state}\n\n{steps}"))
            }
            Section::Create => {
                let purpose = t(
                    "Mit einem OpenAI-Schlüssel steuerst du die App per Sprache: das Mikrofon in der Liste spricht mit \
                     allen Arbeitsbereichen, das Mikrofon im Eingabefeld diktiert deine Nachricht.",
                );
                let about = t(
                    "Gespräche laufen mit deinem eigenen Schlüssel direkt vom iPhone zu OpenAI. Jede \
                     Gesprächsminute kostet etwa 2 bis 5 Cent; nach 2 Minuten Stille endet ein Gespräch von selbst. \
                     Der Schlüssel bleibt im Schlüsselbund dieses iPhones.",
                );
                let mut text = format!("{purpose}\n\n{about}");
                if let Some(cents) = cost {
                    text = format!(
                        "{text} {}",
                        tf("Das letzte Gespräch kostete etwa {} US-Cent.", &[&cents])
                    );
                }
                Some(text)
            }
            Section::Delete => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored() -> Result<Option<String>, Refused> {
        Ok(Some("sk-1".to_owned()))
    }

    fn says(form: &KeyForm) -> String {
        form.footer(Section::Field, None).expect("the field says how it stands")
    }

    #[test]
    fn a_key_can_be_deleted_only_while_there_may_be_one() {
        let mut form = KeyForm::new(Ok(None));
        assert_eq!(form.sections(), [Section::Field, Section::Create]);
        assert!(says(&form).starts_with(t("Noch kein Schlüssel gespeichert.")));
        form = KeyForm::new(stored());
        assert_eq!(form.sections().last(), Some(&Section::Delete));
        assert!(says(&form).starts_with(t("Ein Schlüssel ist gespeichert. Ein neuer ersetzt ihn.")));
        form.deleted(Err(Refused::Status(-1)));
        assert_eq!(form.sections().last(), Some(&Section::Delete), "it is still there");
        assert!(says(&form).contains("status -1"));
        form.deleted(Ok(()));
        assert_eq!(form.sections().len(), 2);
        assert!(!says(&form).contains("status -1"));
    }

    #[test]
    fn a_keychain_that_does_not_answer_is_not_taken_for_an_empty_one() {
        let form = KeyForm::new(Err(Refused::Status(-25308)));
        assert!(says(&form).contains("status -25308"));
        assert!(!says(&form).contains(t("Noch kein Schlüssel gespeichert.")));
        assert_eq!(form.sections().len(), 3);
    }

    #[test]
    fn a_key_that_was_not_saved_says_why_and_what_is_left() {
        let mut form = KeyForm::new(stored());
        form.not_saved(Refused::Status(-1), Ok(None));
        assert!(says(&form).contains("status -1"));
        form.deleted(Ok(()));
        assert!(says(&form).starts_with(t("Noch kein Schlüssel gespeichert.")));
        assert_eq!(KeyForm::typed("  sk-2\n"), Some("sk-2"));
        assert_eq!(KeyForm::typed(" \n"), None);
    }

    #[test]
    fn the_cost_of_the_last_conversation_shows_once_there_was_one() {
        let form = KeyForm::new(stored());
        let without = form.footer(Section::Create, None).expect("a text");
        let with = form.footer(Section::Create, Some("3,1".into())).expect("a text");
        assert!(with.starts_with(&without) && with.contains("3,1"));
        assert_eq!(form.footer(Section::Delete, Some("3,1".into())), None);
    }
}

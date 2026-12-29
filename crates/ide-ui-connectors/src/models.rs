//! The models a server asks by itself (docs/phase-42.md, E653), as the page lists them and the sheet sets one up.

use ide_agent::{Endpoint, ProviderKind};
use ide_connectors::address;
use ide_connectors::wire::{Ability, Call, ServerModel};
use splat_i18n::{t, tf};

/// What the user knows of a model since the page opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Check {
    #[default]
    Unasked,
    Asking,
    Found(Ability),
    Failed(String),
}

/// How a state counts, which decides on its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Weight {
    Good,
    Warning,
    Error,
    Neutral,
}

impl Check {
    /// Its symbol, its words and how it counts.
    pub(crate) fn words(&self) -> (&'static str, String, Weight) {
        match self {
            Check::Unasked => ("circle.dashed", t("Noch nicht geprüft").to_owned(), Weight::Neutral),
            Check::Asking => ("hourglass", t("Das Modell wird geprüft …").to_owned(), Weight::Neutral),
            Check::Found(Ability::CallsTools) => (
                "checkmark.circle.fill",
                t("Antwortet und kann Werkzeuge nutzen").to_owned(),
                Weight::Good,
            ),
            Check::Found(Ability::AnswersOnly) => (
                "exclamationmark.triangle.fill",
                t("Antwortet nur, nutzt keine Werkzeuge: für Automationen ungeeignet").to_owned(),
                Weight::Warning,
            ),
            Check::Found(Ability::Unknown) => ("questionmark.circle", t("Unbekannt").to_owned(), Weight::Neutral),
            Check::Failed(why) => ("xmark.octagon.fill", why.clone(), Weight::Error),
        }
    }
}

pub(crate) fn kind_name(kind: ProviderKind) -> &'static str {
    kind.brand().unwrap_or(match kind {
        ProviderKind::AnthropicCompatible => t("Anthropic-kompatibel"),
        _ => t("OpenAI-kompatibel"),
    })
}

/// The lines under a model's name.
pub(crate) fn detail(model: &ServerModel, check: &Check) -> String {
    format!("{} · {}\n{}", model.model, model.address, check.words().1)
}

/// What the sheet's fields hold.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Draft {
    pub(crate) kind: ProviderKind,
    pub(crate) name: String,
    pub(crate) address: String,
    pub(crate) model: String,
    pub(crate) key: String,
}

/// The field something is wrong with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Address,
    Model,
    Key,
}

impl Draft {
    /// A new model of `kind` at its usual address.
    pub(crate) fn new(kind: ProviderKind) -> Draft {
        Draft {
            kind,
            name: kind_name(kind).to_owned(),
            address: kind.default_base().unwrap_or_default().to_owned(),
            model: String::new(),
            key: String::new(),
        }
    }

    /// `model` to change, without its key, which never leaves the server.
    pub(crate) fn of(model: &ServerModel) -> Draft {
        Draft {
            kind: ProviderKind::from_id(&model.kind).unwrap_or(ProviderKind::OpenAiCompatible),
            name: model.name.clone(),
            address: model.address.clone(),
            model: model.model.clone(),
            key: String::new(),
        }
    }

    /// Turns to `kind`, whose usual name and address replace those of the kind before, but nothing the user typed.
    pub(crate) fn turn_to(&mut self, kind: ProviderKind) {
        let (before, after) = (Draft::new(self.kind), Draft::new(kind));
        for (typed, before, after) in [
            (&mut self.name, before.name, after.name),
            (&mut self.address, before.address, after.address),
        ] {
            if typed.trim().is_empty() || *typed == before {
                *typed = after;
            }
        }
        self.kind = kind;
    }

    /// Whether the server still has a key for it, `kept` being the model as it is there.
    pub(crate) fn keeps_key(&self, kept: Option<&ServerModel>) -> bool {
        let address = self.address.trim().trim_end_matches('/');
        kept.is_some_and(|kept| kept.address == address)
    }

    /// The call that keeps it under `id`, or which field lacks what.
    pub(crate) fn call(&self, id: &str, kept: Option<&ServerModel>) -> Result<Call, (Field, &'static str)> {
        if ide_connectors::address::split(self.address.trim()).is_none() {
            let why = t("Gib eine Adresse ein, die mit https:// oder http:// beginnt.");
            return Err((Field::Address, why));
        }
        if self.model.trim().is_empty() {
            return Err((
                Field::Model,
                t("Gib den Namen des Modells ein, wie der Dienst ihn schreibt."),
            ));
        }
        let key = Some(self.key.trim()).filter(|key| self.kind.takes_key() && !key.is_empty());
        let endpoint = Endpoint::new(id, self.kind, self.name.trim(), self.address.trim());
        let needs_key = self.kind.takes_key() && endpoint.is_first_party();
        if needs_key && key.is_none() && !self.keeps_key(kept) {
            return Err((Field::Key, t("Dieser Dienst braucht einen Schlüssel.")));
        }
        let name = if endpoint.name.is_empty() {
            kind_name(self.kind).to_owned()
        } else {
            endpoint.name
        };
        Ok(Call::SetModel {
            model: ServerModel {
                id: endpoint.id,
                name,
                kind: self.kind.id().to_owned(),
                address: endpoint.base_url,
                model: self.model.trim().to_owned(),
            },
            key: key.map(str::to_owned),
        })
    }

    /// Who gets what automations read.
    pub(crate) fn recipient(&self) -> String {
        let host = address::host_of(self.address.trim());
        if host.is_empty() {
            t("Alles, was eine Automation liest, geht an den Anbieter, den du hier wählst.").to_owned()
        } else {
            tf("Alles, was eine Automation liest, geht an {}.", &[host])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept() -> ServerModel {
        ServerModel {
            id: "m".into(),
            name: "Mine".into(),
            kind: "openai".into(),
            address: "https://api.openai.com/v1".into(),
            model: "large".into(),
        }
    }

    #[test]
    fn another_kind_replaces_only_what_nobody_typed() {
        let mut draft = Draft::new(ProviderKind::Anthropic);
        draft.turn_to(ProviderKind::Ollama);
        assert_eq!(
            (draft.name.as_str(), draft.address.as_str()),
            ("Ollama", "http://localhost:11434/v1")
        );
        draft.address = "http://gpu:11434/v1".into();
        draft.turn_to(ProviderKind::OpenAiCompatible);
        assert_eq!(draft.address, "http://gpu:11434/v1");
        assert_eq!(draft.name, "OpenAI-kompatibel");
    }

    #[test]
    fn a_service_needs_its_key_until_the_server_has_one_for_the_same_address() {
        let mut draft = Draft::new(ProviderKind::OpenAi);
        draft.model = " large ".into();
        assert_eq!(draft.call("m", None).unwrap_err().0, Field::Key);
        assert!(draft.call("m", Some(&kept())).is_ok());
        let elsewhere = ServerModel {
            address: "https://proxy.example/v1".into(),
            ..kept()
        };
        assert_eq!(draft.call("m", Some(&elsewhere)).unwrap_err().0, Field::Key);
        draft.key = " secret ".into();
        let Ok(Call::SetModel { model, key }) = draft.call("m", None) else {
            panic!("it is whole");
        };
        assert_eq!((model.model.as_str(), key.as_deref()), ("large", Some("secret")));
    }

    #[test]
    fn a_local_model_needs_an_address_and_a_name_alone() {
        let mut draft = Draft::new(ProviderKind::Ollama);
        assert_eq!(draft.call("m", None).unwrap_err().0, Field::Model);
        draft.model = "small".into();
        draft.key = "typed before".into();
        assert!(matches!(draft.call("m", None), Ok(Call::SetModel { key: None, .. })));
        draft.address = "localhost".into();
        assert_eq!(draft.call("m", None).unwrap_err().0, Field::Address);
    }

    #[test]
    fn a_kept_model_opens_without_its_key_and_only_a_failure_is_an_error() {
        let draft = Draft::of(&kept());
        assert!(draft.key.is_empty() && draft.kind == ProviderKind::OpenAi);
        assert!(draft.recipient().contains("api.openai.com"));
        let weight = |check: Check| check.words().2;
        assert_eq!(weight(Check::Found(Ability::AnswersOnly)), Weight::Warning);
        assert_eq!(weight(Check::Failed("no".into())), Weight::Error);
        assert!(detail(&kept(), &Check::Unasked).starts_with("large · https://api.openai.com/v1\n"));
    }
}

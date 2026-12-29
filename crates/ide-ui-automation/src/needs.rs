//! What a template needs of a server and what of it is there (docs/phase-42.md, E619).

use std::path::Path;

use ide_automations::templates::{Place, Template};
use ide_connectors::wire::{Kind, Listed, State};
use splat_i18n::t;

use crate::services::Services;

/// One thing a template needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub what: &'static str,
    /// What is there for it, or that nothing is.
    pub detail: String,
    pub is_there: bool,
    /// It is the server's model rather than a connected service.
    pub is_model: bool,
}

/// Whether to offer `listed` first for `place`.
pub fn suits(place: &Place, listed: &Listed) -> bool {
    (place.service).suits(listed.recipe.as_deref(), listed.kind == Kind::Mail)
}

/// How far `template` goes without a source for `place`; none where it does not.
pub fn spares(template: &Template, place: &Place) -> Option<&'static str> {
    if place.needed {
        None
    } else if template.places.iter().any(|place| place.needed) {
        Some(t("Freiwillig"))
    } else {
        Some(t("Mindestens eine Quelle"))
    }
}

/// What `template` needs of a server with `services` for an automation in `project`.
pub fn needs(template: &'static Template, services: &Services, project: Option<&Path>) -> Vec<Need> {
    let connected: Vec<&Listed> = (services.offered(project, "").into_iter())
        .filter(|listed| listed.state != State::SignIn)
        .collect();
    let place = |place: &'static Place| {
        let there = connected.iter().filter(|listed| suits(place, listed));
        let names: Vec<&str> = there.map(|listed| listed.name.as_str()).collect();
        let found = if !names.is_empty() {
            names.join(", ")
        } else if connected.is_empty() {
            t("Noch nicht verbunden.").to_owned()
        } else {
            t("Noch nicht verbunden. Einen anderen Dienst kannst du danach selbst auswählen.").to_owned()
        };
        Need {
            what: place.what(),
            detail: match spares(template, place) {
                Some(words) => format!("{words} · {found}"),
                None => found,
            },
            is_there: !names.is_empty(),
            is_model: false,
        }
    };
    let models: Vec<&str> = services.models.iter().map(|model| model.name.as_str()).collect();
    let model = Need {
        what: t("Modell"),
        detail: if models.is_empty() {
            t("Kein Modell eingerichtet").to_owned()
        } else {
            models.join(", ")
        },
        is_there: !models.is_empty(),
        is_model: true,
    };
    template.places.iter().map(place).chain([model]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::tests::listed;

    #[test]
    fn a_template_names_what_is_there_and_what_is_missing() {
        let template = Template::find("sentry-errors").unwrap();
        let mut services = Services::default();
        let there = |services: &Services| {
            let needs = needs(template, services, None);
            needs.iter().map(|need| need.is_there).collect::<Vec<_>>()
        };
        assert_eq!(there(&services), [false, false]);
        services.connections = vec![listed("own")];
        assert!(needs(template, &services, None)[0].detail.contains("selbst auswählen"));
        services.connections[0].recipe = Some("sentry".into());
        assert_eq!(there(&services), [true, false]);
        services.connections[0].state = State::SignIn;
        assert_eq!(there(&services), [false, false], "nobody can use it before the sign-in");
    }

    #[test]
    fn a_template_without_a_needed_place_still_wants_one_source() {
        let words = |id| {
            let template = Template::find(id).unwrap();
            spares(template, &template.places[0])
        };
        assert_eq!(words("morning"), Some("Mindestens eine Quelle"));
        assert_eq!(words("merge-requests"), None);
    }
}

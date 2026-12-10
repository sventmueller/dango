//! What the part about commit messages says of the providers allowed to get changes.

use ide_agent::Endpoint;
use ide_ui_git::message::source::CLAUDE;
use splat_i18n::{t, tf};

/// What the line about consent says: the providers allowed so far, or that there are none.
pub fn allowed_text(ids: &[String], endpoints: &[Endpoint]) -> String {
    if ids.is_empty() {
        return t("Noch kein Anbieter hat die Erlaubnis, Änderungen zu bekommen.").to_string();
    }
    let names: Vec<String> = ids
        .iter()
        .map(|id| {
            if id == CLAUDE {
                return "Claude (claude -p)".to_string();
            }
            endpoints
                .iter()
                .find(|e| e.id == *id)
                .map_or_else(|| id.clone(), |e| e.name.clone())
        })
        .collect();
    tf("Erlaubt: {}", &[&names.join(", ")])
}

#[cfg(test)]
mod tests {
    use ide_agent::ProviderKind;

    use super::*;

    #[test]
    fn the_consent_line_names_the_providers_by_their_names() {
        let endpoints = vec![Endpoint::preset(ProviderKind::Anthropic).unwrap()];
        assert!(allowed_text(&[], &endpoints).starts_with("Noch kein"));
        let text = allowed_text(&["anthropic".into(), CLAUDE.into(), "gone".into()], &endpoints);
        assert_eq!(text, "Erlaubt: Anthropic, Claude (claude -p), gone");
    }

    #[test]
    fn claude_is_named_without_any_endpoint() {
        assert_eq!(allowed_text(&[CLAUDE.into()], &[]), "Erlaubt: Claude (claude -p)");
    }

    #[test]
    fn a_renamed_endpoint_shows_its_new_name() {
        let mut endpoint = Endpoint::preset(ProviderKind::Anthropic).unwrap();
        endpoint.name = "Firma".into();
        assert_eq!(allowed_text(&[endpoint.id.clone()], &[endpoint]), "Erlaubt: Firma");
    }
}

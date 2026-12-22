//! The CI tab's lists as stored entries and as rows: host rules `host[/prefix]=service[@api]` and OAuth apps `host=id`.

use ide_ci::{HostRule, Kind, Place};
use ide_core::explain::Explained;
use splat_i18n::tf;

/// The host rules `entries` as the table shows them: the place, with the API's where that is another, then the service; an entry the app does not
/// understand shows as it is, with a question mark.
pub fn host_rows(entries: &[String]) -> Vec<[String; 2]> {
    entries
        .iter()
        .map(|entry| match HostRule::parse(entry) {
            Some(HostRule { place, kind, api }) => {
                let shown = api.map_or_else(|| place.to_string(), |api| format!("{place} → {api}"));
                [shown, kind.name().into()]
            }
            None => [entry.clone(), "?".into()],
        })
        .collect()
}

/// The OAuth apps `entries` as the table shows them: the host, then the app's id.
pub fn app_rows(entries: &[String]) -> Vec<[String; 2]> {
    entries
        .iter()
        .map(|entry| {
            let (host, id) = entry.split_once('=').unwrap_or((entry, ""));
            [host.to_string(), id.to_string()]
        })
        .collect()
}

/// The host rules `entries` with the rule that `place` is run by `kind`, its API at `api` unless that is empty, in place
/// of one for the same place; else why a place is not one, in the user's words.
pub fn with_rule(entries: &[String], place: &str, kind: Kind, api: &str) -> Result<Vec<String>, Explained> {
    let api = match api.trim() {
        "" => None,
        api => Some(typed(api)?),
    };
    let rule = HostRule {
        place: typed(place.trim())?,
        kind,
        api,
    };
    let mut kept: Vec<String> = entries
        .iter()
        .filter(|entry| HostRule::parse(entry).is_none_or(|known| known.place != rule.place))
        .cloned()
        .collect();
    kept.push(rule.entry());
    Ok(kept)
}

/// The place the user typed, also as a URL.
fn typed(text: &str) -> Result<Place, Explained> {
    let bare = ["https://", "http://"]
        .iter()
        .find_map(|scheme| text.strip_prefix(scheme))
        .unwrap_or(text);
    Place::parse(bare).ok_or_else(|| Explained(tf("„{}“ ist kein Host, den die App versteht.", &[text])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_for_an_ssh_alias_names_the_host_of_the_api() {
        let entries = vec!["forgejo=gitea".to_string()];
        let entries = with_rule(&entries, "forgejo", Kind::Forgejo, " https://Code.example.com/ ").unwrap();
        assert_eq!(entries, ["forgejo=forgejo@code.example.com"]);
        assert_eq!(
            host_rows(&entries),
            [["forgejo → code.example.com".to_string(), "Forgejo".to_string()]]
        );
        let refused = with_rule(&entries, "forgejo", Kind::Forgejo, "bad host!").unwrap_err();
        assert!(refused.0.contains("bad host!"), "{refused:?}");
    }

    #[test]
    fn a_rule_for_the_same_place_replaces_the_old_one() {
        let entries = vec!["git.example.com=github".to_string()];
        let entries = with_rule(&entries, " https://git.example.com ", Kind::GitLab, "").unwrap();
        assert_eq!(
            host_rows(&entries),
            [["git.example.com".to_string(), "GitLab".to_string()]]
        );
        let entries = with_rule(&entries, "code.example.com:8443/gitlab", Kind::GitLab, "").unwrap();
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn the_scheme_is_dropped_and_the_host_lowered() {
        let entries = with_rule(&[], "http://Git.Example.COM/", Kind::GitHub, "").unwrap();
        assert_eq!(entries, ["git.example.com=github"]);
        let entries = with_rule(&[], "https://code.example.com/group/", Kind::GitLab, "").unwrap();
        assert_eq!(entries, ["code.example.com/group=gitlab"]);
    }

    #[test]
    fn rules_for_another_prefix_on_the_same_host_are_kept() {
        let entries = vec![
            "code.example.com/a=gitlab".to_string(),
            "code.example.com=github".to_string(),
        ];
        let entries = with_rule(&entries, "code.example.com/b", Kind::GitLab, "").unwrap();
        assert_eq!(
            entries,
            [
                "code.example.com/a=gitlab",
                "code.example.com=github",
                "code.example.com/b=gitlab"
            ]
        );
        let entries = with_rule(&entries, "code.example.com/a", Kind::GitHub, "").unwrap();
        assert_eq!(
            entries,
            [
                "code.example.com=github",
                "code.example.com/b=gitlab",
                "code.example.com/a=github"
            ]
        );
    }

    #[test]
    fn entries_the_app_does_not_understand_survive_a_new_rule() {
        let entries = vec!["nonsense".to_string()];
        let entries = with_rule(&entries, "git.example.com", Kind::GitHub, "").unwrap();
        assert_eq!(entries, ["nonsense", "git.example.com=github"]);
    }

    #[test]
    fn hosts_with_bad_characters_or_ports_are_refused() {
        for place in ["git example.com", "git.example.com:99999", "host/a?b", "https://"] {
            let refused = with_rule(&[], place, Kind::GitHub, "").unwrap_err();
            assert!(refused.0.contains(place.trim()), "{place}: {refused:?}");
        }
    }

    #[test]
    fn a_rule_with_a_prefix_shows_host_and_prefix_together() {
        assert_eq!(
            host_rows(&["code.example.com:8443/gitlab=GitLab".to_string()]),
            [["code.example.com:8443/gitlab".to_string(), "GitLab".to_string()]]
        );
    }

    #[test]
    fn an_app_id_may_hold_an_equals_sign() {
        assert_eq!(app_rows(&["h=a=b".to_string()]), [["h".to_string(), "a=b".to_string()]]);
    }

    #[test]
    fn a_place_that_is_no_host_is_refused_in_words() {
        let refused = with_rule(&[], "", Kind::GitHub, "").unwrap_err();
        assert!(refused.0.contains("kein Host"), "{refused:?}");
    }

    #[test]
    fn entries_the_app_does_not_understand_still_show() {
        assert_eq!(host_rows(&["?".to_string()])[0][1], "?");
        assert_eq!(
            app_rows(&["git.example.com=abc".to_string(), "bare".to_string()]),
            [
                ["git.example.com".to_string(), "abc".to_string()],
                ["bare".to_string(), String::new()]
            ]
        );
    }
}

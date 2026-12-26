//! What the CI panel decides without AppKit (E98): the panel's state from `ide_ci::panel`, which buttons apply, why the
//! list is empty, and how it words states, ages, token sources and errors.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_ci::{Error, Source, State};
use splat_i18n::{t, tf};

pub(crate) use ide_ci::panel::*;

pub(crate) type PanelState = ide_ci::panel::State;

/// Whether the service runs workflow files and calls its changes pull requests, unlike GitLab.
pub(crate) fn runs_workflows(state: &PanelState) -> bool {
    state.forge.as_ref().is_some_and(|f| f.kind.runs_workflows())
}

/// Which of the header's buttons can be pressed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Abilities {
    pub(crate) rerun: bool,
    pub(crate) cancel: bool,
    pub(crate) start: bool,
    pub(crate) add: bool,
    /// Why no run can be started, or what the button does.
    pub(crate) start_tip: String,
}

impl Abilities {
    pub(crate) fn of(state: &PanelState) -> Abilities {
        let workflows = runs_workflows(state);
        let on_branch = state.head.branch.is_some();
        let startable = on_branch && (!workflows || !state.workflows.is_empty());
        let ready = !state.busy && state.client.is_some();
        Abilities {
            rerun: ready && state.runs.iter().any(|r| r.run.state == State::Failed),
            cancel: ready && state.runs.iter().any(|r| r.run.state.is_active()),
            start: ready && startable,
            add: state.client.is_some() && (on_branch || state.tab != Tab::Changes),
            start_tip: match (workflows, startable, &state.workflows_problem) {
                (true, false, Some(why)) if on_branch => {
                    tf("Die Workflows dieses Stands ließen sich nicht lesen: {}", &[why])
                }
                (true, false, None) if on_branch => {
                    t("Kein Workflow dieses Stands lässt sich von Hand starten (workflow_dispatch).").into()
                }
                (_, false, _) => t("Ohne Branch lässt sich kein Lauf starten.").into(),
                _ => t("Lauf starten …").into(),
            },
        }
    }
}

/// Why the list is empty, unless it shows rows.
pub(crate) fn empty_note(state: &PanelState) -> Option<String> {
    let none = match state.tab {
        Tab::Runs if state.runs.is_empty() => t("Für diesen Commit gibt es keine Läufe."),
        Tab::Runs => return None,
        _ if state.items_problem.is_some() => return state.items_problem.clone(),
        _ if !state.items.is_empty() => return None,
        Tab::Changes if runs_workflows(state) => t("Keine offenen Pull Requests."),
        Tab::Changes => t("Keine offenen Merge Requests."),
        Tab::Issues => t("Keine offenen Issues."),
    };
    Some(none.to_string())
}

/// The symbol of `state`; its colour and word say the same for those who do not see the colour.
pub(crate) fn symbol(state: State) -> &'static str {
    match state {
        State::Queued => "clock",
        State::Running => "circle.dotted.circle",
        State::Success => "checkmark.circle.fill",
        State::Failed => "xmark.circle.fill",
        State::Cancelled => "slash.circle",
        State::Skipped => "arrow.uturn.right.circle",
        State::Manual => "hand.raised.circle",
        State::Neutral => "minus.circle",
    }
}

pub(crate) fn word(state: State) -> &'static str {
    match state {
        State::Queued => t("wartet"),
        State::Running => t("läuft"),
        State::Success => t("erfolgreich"),
        State::Failed => t("fehlgeschlagen"),
        State::Cancelled => t("abgebrochen"),
        State::Skipped => t("übersprungen"),
        State::Manual => t("wartet auf Start von Hand"),
        State::Neutral => t("ohne Ergebnis"),
    }
}

/// How long ago `seconds` since 1970 was.
pub(crate) fn ago(seconds: i64) -> String {
    let at = UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds).unwrap_or(0));
    ide_ui_agent::age(at.min(SystemTime::now()))
}

pub(crate) fn took(seconds: i64) -> String {
    ide_ui_agent::elapsed(Duration::from_secs(u64::try_from(seconds).unwrap_or(0)))
}

/// Where the token came from, in words.
pub(crate) fn source(source: &Source) -> String {
    match source {
        Source::Keychain => t("Schlüsselbund").into(),
        Source::Gh => "gh".into(),
        Source::Glab => "glab".into(),
        Source::Environment(name) => tf("Umgebung ({})", &[name]),
    }
}

/// What went wrong, in the panel's words.
pub fn problem(error: &Error) -> String {
    match error {
        Error::Unauthorized { host } => tf("{} nimmt den Token nicht an.", &[host]),
        Error::Forbidden { message } => tf("Der Token darf das nicht: {}", &[message]),
        Error::MissingScope { host, scope } if scope.is_empty() => tf(
            "Dem Token von {} fehlen Schreibrechte: bei GitHub für Pull Requests und Issues, bei GitLab der Bereich „api“.",
            &[host],
        ),
        Error::MissingScope { host, scope } => tf("Dem Token von {} fehlt das Recht „{}“.", &[host, scope]),
        Error::NotFound { .. } => t("Das Repository gibt es dort nicht, oder der Token sieht es nicht.").into(),
        Error::RateLimited { until: Some(until) } => tf(
            "Zu viele Anfragen; der Dienst nimmt in {} wieder welche an.",
            &[&took((*until - ide_ci::now()).max(0))],
        ),
        Error::RateLimited { until: None } => t("Zu viele Anfragen; versuch es gleich noch einmal.").into(),
        Error::Http { status, message } => tf("Der Dienst meldet {}: {}", &[&status.to_string(), message]),
        Error::Network(message) => tf("Der Dienst ist nicht erreichbar: {}", &[message]),
        Error::Decode(message) => tf("Unerwartete Antwort: {}", &[message]),
        Error::Git(reason) => tf("Git konnte das Repository nicht lesen. {}", &[reason]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: [State; 8] = [
        State::Queued,
        State::Running,
        State::Success,
        State::Failed,
        State::Cancelled,
        State::Skipped,
        State::Manual,
        State::Neutral,
    ];

    #[test]
    fn every_state_has_a_symbol_and_a_word_of_its_own() {
        let symbols: std::collections::HashSet<_> = STATES.iter().map(|s| symbol(*s)).collect();
        let words: std::collections::HashSet<_> = STATES.iter().map(|s| word(*s)).collect();
        assert_eq!(symbols.len(), STATES.len());
        assert_eq!(words.len(), STATES.len());
    }

    #[test]
    fn nothing_can_be_done_without_a_client_and_the_start_button_says_why_not() {
        let mut state = crate::rows::rules::testing::state();
        let without = Abilities::of(&state);
        assert!(!without.rerun && !without.cancel && !without.start && !without.add);
        assert_eq!(without.start_tip, t("Ohne Branch lässt sich kein Lauf starten."));
        state.head.branch = Some("main".into());
        assert_eq!(
            Abilities::of(&state).start_tip,
            t("Kein Workflow dieses Stands lässt sich von Hand starten (workflow_dispatch).")
        );
        state.workflows_problem = Some("kaputt".into());
        assert!(Abilities::of(&state).start_tip.ends_with("kaputt"));
        let mut gitlab = crate::rows::rules::testing::state_on("https://gitlab.com/a/b.git");
        gitlab.head.branch = Some("main".into());
        assert_eq!(Abilities::of(&gitlab).start_tip, t("Lauf starten …"));
    }

    #[test]
    fn an_empty_list_says_what_there_is_none_of_and_a_failed_read_why() {
        let mut state = crate::rows::rules::testing::state();
        assert_eq!(empty_note(&state), None);
        state.runs.clear();
        assert_eq!(
            empty_note(&state).as_deref(),
            Some(t("Für diesen Commit gibt es keine Läufe."))
        );
        state.tab = Tab::Changes;
        assert_eq!(empty_note(&state).as_deref(), Some(t("Keine offenen Pull Requests.")));
        state.items_problem = Some("503".into());
        assert_eq!(empty_note(&state).as_deref(), Some("503"));
    }

    #[test]
    fn a_token_names_where_it_came_from() {
        assert_eq!(source(&Source::Keychain), t("Schlüsselbund"));
        assert_eq!(source(&Source::Gh), "gh");
        assert_eq!(source(&Source::Glab), "glab");
        assert!(source(&Source::Environment("GITLAB_TOKEN")).contains("GITLAB_TOKEN"));
    }

    #[test]
    fn each_error_says_what_the_service_answered() {
        let said = [
            (
                Error::Unauthorized {
                    host: "gitlab.com".into(),
                },
                "gitlab.com",
            ),
            (
                Error::Forbidden {
                    message: "read-only".into(),
                },
                "read-only",
            ),
            (
                Error::Http {
                    status: 502,
                    message: "Bad Gateway".into(),
                },
                "502: Bad Gateway",
            ),
            (Error::Network("refused".into()), "refused"),
            (Error::Decode("missing id".into()), "missing id"),
        ];
        for (error, words) in said {
            assert!(problem(&error).contains(words), "{error:?}: {}", problem(&error));
        }
        assert_eq!(
            problem(&Error::NotFound { what: "run".into() }),
            t("Das Repository gibt es dort nicht, oder der Token sieht es nicht.")
        );
        assert_eq!(
            problem(&Error::RateLimited { until: None }),
            t("Zu viele Anfragen; versuch es gleich noch einmal.")
        );
        let later = problem(&Error::RateLimited {
            until: Some(ide_ci::now() + 120),
        });
        assert!(later.contains(&took(120)) || later.contains(&took(119)), "{later}");
    }

    #[test]
    fn a_negative_duration_reads_as_none_at_all() {
        assert_eq!(took(-5), took(0));
        assert_eq!(took(0), "< 1 s");
        assert_eq!(took(61), "1 min 1 s");
    }

    #[test]
    fn a_missing_scope_names_it_or_explains_the_write_rights_when_unnamed() {
        let named = problem(&Error::MissingScope {
            host: "github.com".into(),
            scope: "workflow".into(),
        });
        assert_eq!(named, "Dem Token von github.com fehlt das Recht „workflow“.");
        let unnamed = problem(&Error::MissingScope {
            host: "gitlab.com".into(),
            scope: String::new(),
        });
        assert!(
            unnamed.starts_with("Dem Token von gitlab.com fehlen Schreibrechte"),
            "{unnamed}"
        );
    }

    #[test]
    fn a_rate_limit_already_over_waits_no_time() {
        let past = problem(&Error::RateLimited {
            until: Some(ide_ci::now() - 60),
        });
        assert!(past.contains(&took(0)), "{past}");
    }
}

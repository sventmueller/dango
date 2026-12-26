//! The words the screens name agents, sessions and their states with.

use ide_companion::{Kind, Session, Status};
use splat_i18n::{t, tf};

pub(crate) fn kind_title(kind: Kind) -> &'static str {
    match kind {
        Kind::Terminal => t("Terminal"),
        Kind::Agent => t("Agenten"),
        Kind::Order => t("Aufträge"),
    }
}

pub(crate) fn status_text(status: Status) -> &'static str {
    match status {
        Status::Running => t("Läuft"),
        Status::Waiting => t("Wartet"),
        Status::Idle => t("Bereit"),
        Status::Failed => t("Fehlgeschlagen"),
    }
}

/// That the data of paired servers was damaged, for every place that may lack one of them now.
pub(crate) fn pairings_lost() -> &'static str {
    t(
        "Die gespeicherten Kopplungen waren beschädigt und ließen sich nicht lesen. Ein Server, der hier fehlt, muss neu gekoppelt werden.",
    )
}

/// The status as the word after a name or at the head of a second line, such as "läuft", lowercase as a verb there.
pub(crate) fn status_word(status: Status) -> String {
    lowercase_first(status_text(status))
}

pub(crate) fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

/// How many work, such as "3 arbeiten" or "arbeitet"; `None` for none.
pub(crate) fn working(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some(lowercase_first(t("Arbeitet"))),
        n => Some(tf("{} arbeiten", &[&n.to_string()])),
    }
}

/// How many wait for the user, such as "2 warten" or "wartet"; `None` for none.
pub(crate) fn waiting(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some(lowercase_first(t("Wartet"))),
        n => Some(tf("{} warten", &[&n.to_string()])),
    }
}

/// The name agent `id` goes by, such as Claude for `claude-acp`.
pub(crate) fn agent_name(id: &str) -> String {
    if id == "opencode" {
        return "OpenCode".into();
    }
    let base = id.strip_suffix("-acp").unwrap_or(id);
    let mut chars = base.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// What `session` is called: a terminal by the agent or command that runs in it, as its own screen names it, else by
/// its title.
pub(crate) fn session_name(session: &Session) -> String {
    match session.agent_at_work() {
        Some(agent) if session.kind == Kind::Terminal => agent_name(agent),
        _ => session.running_command().unwrap_or(&session.title).to_owned(),
    }
}

/// What the line below [`session_name`] adds: the title where a running command took its place, else the detail.
pub(crate) fn session_detail(session: &Session) -> &str {
    match session.running_command() {
        Some(_) => &session.title,
        None => &session.detail,
    }
}

/// What closing a terminal on `server`, or on the Mac itself, does.
pub(crate) fn closes_terminal(server: Option<&str>) -> String {
    match server {
        Some(server) => tf(
            "Das Terminal schließt auf {}. Ein Befehl, der darin läuft, endet.",
            &[server],
        ),
        None => t("Das Terminal schließt auf dem Mac. Ein Befehl, der darin läuft, endet.").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_goes_by_its_product_name() {
        for (id, name) in [
            ("claude-acp", "Claude"),
            ("codex", "Codex"),
            ("opencode", "OpenCode"),
            ("", ""),
        ] {
            assert_eq!(agent_name(id), name);
        }
    }

    #[test]
    fn only_the_first_letter_turns_lowercase() {
        assert_eq!(lowercase_first("Älter als Heute"), "älter als Heute");
        assert_eq!(lowercase_first(""), "");
    }
}

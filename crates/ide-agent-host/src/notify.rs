//! The notices that tell the user that an agent finished or waits for an answer; who posts them is the process's own
//! [`Notifier`]: the app through its window's notifications, the server app through its own, a Linux server by its log.

use splat_i18n::tf;

/// One notice for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Tells the notices of one session from the others, so a newer one replaces the older.
    pub key: String,
    pub title: String,
    pub body: String,
}

impl Notice {
    /// That `agent` finished, titled `title`.
    pub fn finished(key: &str, title: &str, agent: &str) -> Notice {
        Notice {
            key: key.to_string(),
            title: title.to_string(),
            body: tf("{} ist fertig.", &[agent]),
        }
    }

    /// That `agent` waits for the user's answer, titled `title`.
    pub fn waits(key: &str, title: &str, agent: &str) -> Notice {
        Notice {
            key: key.to_string(),
            title: title.to_string(),
            body: tf("{} wartet auf deine Antwort.", &[agent]),
        }
    }
}

/// Posts notices the way the process can.
pub trait Notifier: Send + Sync {
    /// Shows `notice` to the user.
    fn post(&self, notice: &Notice);
}

/// The notifier of a process without notifications, which writes each notice to its log.
#[derive(Debug, Default, Clone, Copy)]
pub struct Logged;

impl Notifier for Logged {
    fn post(&self, notice: &Notice) {
        ide_core::diag::report("notice", format!("{}: {}", notice.title, notice.body));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_names_the_agent_in_its_words() {
        assert_eq!(Notice::finished("k", "Fix", "Claude").body, "Claude ist fertig.");
        assert_eq!(
            Notice::waits("k", "Fix", "Codex").body,
            "Codex wartet auf deine Antwort."
        );
    }
}

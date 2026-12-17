//! Which iPhone command opened which session (E417): the Mac or server that carries out a new thread notes the session
//! it started under the command's id, and its snapshot names that id at the session for as long as the iPhone may still
//! wait for it.

use std::collections::HashMap;

use crate::COMMAND_LIFETIME_MS;

/// The sessions opened by an iPhone's command lately, by the session's key, which the writer of the snapshot chooses.
#[derive(Debug, Default)]
pub struct Born {
    opened: HashMap<String, (String, f64)>,
}

impl Born {
    /// Notes that command `command` opened the session `key` at `now`, in milliseconds since 1970.
    pub fn note(&mut self, key: &str, command: &str, now: f64) {
        self.forget_before(now);
        self.opened.insert(key.to_owned(), (command.to_owned(), now));
    }

    /// The command that opened session `key`, while an iPhone may still wait for it at `now`.
    pub fn command(&self, key: &str, now: f64) -> Option<String> {
        let (command, at) = self.opened.get(key)?;
        (now - at <= COMMAND_LIFETIME_MS).then(|| command.clone())
    }

    fn forget_before(&mut self, now: f64) {
        self.opened.retain(|_, (_, at)| now - *at <= COMMAND_LIFETIME_MS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_names_its_command_while_the_iphone_may_wait_for_it() {
        let mut born = Born::default();
        born.note("a-1", "c-1", 1_000.0);
        assert_eq!(born.command("a-1", 2_000.0), Some("c-1".into()));
        assert_eq!(born.command("a-2", 2_000.0), None);
        assert_eq!(born.command("a-1", 1_000.0 + COMMAND_LIFETIME_MS + 1.0), None);
        born.note("a-2", "c-2", 1_000.0 + COMMAND_LIFETIME_MS + 1.0);
        assert!(born.opened.len() == 1, "the old entry went");
    }
}

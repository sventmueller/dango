//! Which prompts of the outbox may go now, and what is said of one that was not kept or not answered.

use std::cell::Cell;
use std::collections::HashSet;

use ide_companion::deliver::Failure;
use ide_companion::outbox::{Entry, Full};
use splat_i18n::t;

/// Why a prompt did not go into the outbox, so it is not on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unkept {
    Full,
    Unreadable,
    Unwritten,
}

impl Unkept {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Unkept::Full => t("Zu viele Prompts warten auf das Senden."),
            Unkept::Unreadable => t("Die wartenden Prompts ließen sich nicht lesen."),
            Unkept::Unwritten => t("Der Prompt ließ sich nicht speichern."),
        }
    }
}

impl From<Full> for Unkept {
    fn from(_: Full) -> Unkept {
        Unkept::Full
    }
}

/// Whether something the user sent is being stored, during which another tap would send it a second time.
#[derive(Debug, Default)]
pub(crate) struct Storing(Cell<bool>);

impl Storing {
    /// Storing begins, unless it did already; whether it does.
    pub(crate) fn begin(&self) -> bool {
        !self.0.replace(true)
    }

    /// It is stored, or it failed and may be sent again.
    pub(crate) fn end(&self) {
        self.0.set(false);
    }
}

/// The prompts of `queues`, by thread in order, whose write has landed, unlike that of the `unconfirmed`, and before the
/// first listing of this run without those to a server tab, whose session may have another id by now. A thread's
/// prompts stop at the first that may not go, so none overtakes another.
pub(crate) fn ready(queues: Vec<Vec<Entry>>, unconfirmed: &HashSet<String>, listed: bool) -> Vec<Vec<Entry>> {
    (queues.into_iter())
        .map(|queue| {
            (queue.into_iter())
                .take_while(|entry| !unconfirmed.contains(&entry.command.id) && (listed || entry.tab.is_none()))
                .collect::<Vec<_>>()
        })
        .filter(|queue| !queue.is_empty())
        .collect()
}

/// The threads among `queues` a way leads to now, by the target `has_way` gets, and whether others wait for one. Until
/// it is `decided` which servers answer, those whose way is `undecided` wait without a look of their own.
pub(crate) fn with_way(
    mut queues: Vec<Vec<Entry>>,
    decided: bool,
    undecided: impl Fn(&str) -> bool,
    has_way: impl Fn(&str) -> bool,
) -> (Vec<Vec<Entry>>, bool) {
    let target = |queue: &[Entry]| {
        queue
            .first()
            .map_or_else(String::new, |entry| entry.target().to_owned())
    };
    queues.retain(|queue| decided || !undecided(&target(queue)));
    let all = queues.len();
    queues.retain(|queue| has_way(&target(queue)));
    let wait = queues.len() < all;
    (queues, wait)
}

/// What the diagnostic log says of a prompt answered with `answer`; a delivered one is noted as it leaves the outbox.
pub(crate) fn word(answer: &Result<(), Failure>) -> Option<&'static str> {
    match answer {
        Ok(()) => None,
        Err(Failure::Refused(_)) => Some("refused"),
        Err(Failure::Unclear(_)) => Some("unclear"),
        Err(Failure::Lost(_)) => Some("lost"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_companion::{Action, Command};

    fn prompt(session: &str, id: &str, tab: Option<&str>) -> Entry {
        let command = Command {
            id: id.into(),
            sent: 0.0,
            action: Action::Prompt {
                session: session.into(),
                text: id.into(),
                images: Vec::new(),
            },
            spoken: false,
        };
        Entry {
            tab: tab.map(str::to_owned),
            ..Entry::new(command, Vec::new())
        }
    }

    fn ids(queues: &[Vec<Entry>]) -> Vec<Vec<&str>> {
        (queues.iter())
            .map(|queue| queue.iter().map(|entry| entry.command.id.as_str()).collect())
            .collect()
    }

    #[test]
    fn a_prompt_not_written_yet_holds_back_those_behind_it_in_its_thread() {
        let queues = vec![
            vec![
                prompt("m-1", "a", None),
                prompt("m-1", "b", None),
                prompt("m-1", "c", None),
            ],
            vec![prompt("m-2", "d", None)],
        ];
        let open = HashSet::from(["b".to_owned(), "d".to_owned()]);
        assert_eq!(ids(&ready(queues.clone(), &open, true)), [["a"]]);
        assert_eq!(
            ids(&ready(queues, &HashSet::new(), true)),
            [vec!["a", "b", "c"], vec!["d"]]
        );
    }

    #[test]
    fn a_prompt_to_a_server_tab_waits_for_the_tabs_session() {
        let queues = vec![vec![prompt("s-1", "a", Some("tab"))], vec![prompt("m-1", "b", None)]];
        let none = HashSet::new();
        assert_eq!(ids(&ready(queues.clone(), &none, false)), [["b"]]);
        assert_eq!(ids(&ready(queues, &none, true)), [["a"], ["b"]]);
    }

    #[test]
    fn a_thread_without_a_way_is_looked_at_again_and_does_not_hold_up_others() {
        let queues = vec![vec![prompt("s-1", "a", None)], vec![prompt("m-1", "b", None)]];
        let server = |target: &str| target.starts_with("s-");
        let mac = |target: &str| target.starts_with("m-");
        let (going, wait) = with_way(queues.clone(), true, server, mac);
        assert_eq!((ids(&going), wait), (vec![vec!["b"]], true));
        let (going, wait) = with_way(queues.clone(), false, server, |_| true);
        assert_eq!(
            (ids(&going), wait),
            (vec![vec!["b"]], false),
            "the round of the servers sends it"
        );
        let (going, wait) = with_way(queues, true, server, |_| true);
        assert_eq!((going.len(), wait), (2, false));
    }

    #[test]
    fn a_second_tap_sends_nothing_until_the_first_is_stored_or_failed() {
        let storing = Storing::default();
        assert!(storing.begin());
        assert!(!storing.begin());
        assert!(!storing.begin(), "a refused tap ends nothing");
        storing.end();
        assert!(storing.begin());
    }

    #[test]
    fn each_failure_has_a_word_and_a_reason_of_its_own() {
        assert_eq!(word(&Ok(())), None);
        let failures = [
            Failure::Refused("a".into()),
            Failure::Unclear("b".into()),
            Failure::Lost("c".into()),
        ];
        let words: HashSet<_> = failures.into_iter().filter_map(|failure| word(&Err(failure))).collect();
        assert_eq!(words.len(), 3);
        let reasons = [Unkept::from(Full), Unkept::Unreadable, Unkept::Unwritten].map(Unkept::reason);
        assert_eq!(HashSet::from(reasons).len(), 3);
    }
}

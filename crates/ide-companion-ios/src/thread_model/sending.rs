//! The prompts of this screen on their way: as they go into the outbox, come back from it after a relaunch, and go
//! again after a failure (E410–E413).

use std::path::PathBuf;

use ide_companion::outbox::Entry;
use ide_companion::prompts::{Retry, Unsent, retry};
use ide_companion::{Action, Command, Session, jpegs};

use crate::feed::{Feed, Sending};

/// The action that sends `text` with images of these `names` to thread `session`.
pub(crate) fn prompt(session: String, text: String, names: impl Iterator<Item = Option<String>>) -> Action {
    Action::Prompt {
        session,
        text,
        images: jpegs(names),
    }
}

/// Shows prompt `command` with the files of `images` in `feed` and gives its entry for the outbox, addressed to the
/// tab and workspace of the thread as `listed`.
pub(crate) fn note(feed: &mut Feed, command: Command, images: Vec<PathBuf>, listed: Option<&Session>) -> Entry {
    let mut entry = Entry::new(command, images);
    if let Some(listed) = listed {
        entry.tab.clone_from(&listed.tab);
        entry.agent.clone_from(&listed.agent);
        entry.workspace = Some(listed.workspace.clone());
    }
    let id = &entry.command.id;
    feed.prompt(id, entry.text(), entry.images.clone(), entry.command.sent);
    entry.known = feed.known(id);
    entry
}

/// Shows the prompts of the outbox's `entries` in `feed` as they stand at `now`; gives the ids of those whose rows say
/// that they no longer go.
pub(crate) fn restore(feed: &mut Feed, entries: Vec<Entry>, now: f64) -> Vec<String> {
    let mut seen = Vec::new();
    for entry in entries {
        let failure = Sending::restored(&entry, now);
        let known = entry.known.as_ref().map(|known| known.iter().copied().collect());
        let shown = (entry.text(), entry.images.clone(), entry.command.sent);
        let stuck = failure.is_some() || entry.hold(now).is_some();
        feed.restore(&entry.command.id, shown, known, failure);
        if stuck {
            seen.push(entry.command.id);
        }
    }
    seen
}

/// How a prompt that the user sends once more goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Again {
    /// Not now: it is gone, or the outbox was not read and may still hold it.
    Not,
    /// Under its id, as the Mac may still carry it out.
    Same,
    /// As a new prompt in its place.
    Anew,
    /// No longer, which its row says from now on.
    Unsent(Unsent),
}

/// Decides how prompt `id` of `feed` goes once more at `now`, with its entry `kept` in the outbox, whose file was
/// `ready` or not, and notes on its row that it goes or why it cannot.
pub(crate) fn again(feed: &mut Feed, id: &str, kept: Option<&Entry>, ready: bool, now: f64) -> Again {
    let Some(sent) = feed.sent(id) else {
        return Again::Not;
    };
    match retry(&sent, kept, ready, now) {
        Retry::Wait => Again::Not,
        Retry::New => Again::Anew,
        Retry::Again => {
            feed.resending(id);
            Again::Same
        }
        Retry::Unsent(why) => {
            feed.failed(id, Sending::Unsent(why));
            Again::Unsent(why)
        }
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::outbox::Note;
    use ide_companion::{COMMAND_LIFETIME_MS, Role, Status};

    use super::super::samples::{NOW, feed, line, session, view};
    use super::*;
    use crate::feed::Row;

    fn command(id: &str) -> Command {
        Command {
            id: id.into(),
            sent: NOW,
            action: prompt("s".into(), "Go on".into(), std::iter::empty()),
        }
    }

    fn state(feed: &Feed, now: f64) -> Option<Sending> {
        feed.rows(now).into_iter().find_map(|row| match row {
            Row::Prompt { state, .. } => Some(state),
            _ => None,
        })
    }

    #[test]
    fn a_prompt_goes_out_addressed_to_its_tab_and_against_the_lines_it_knew() {
        let mut read = view(Status::Idle, Vec::new());
        read.lines = vec![line(4, Role::User, "Go on"), line(5, Role::Agent, "Done")];
        let mut feed = feed(read);
        let listed = Session {
            tab: Some("t".into()),
            ..session("s")
        };
        let entry = note(&mut feed, command("c"), Vec::new(), Some(&listed));
        assert_eq!(entry.known, Some(vec![4]), "an earlier message with its text is not it");
        assert_eq!(
            (entry.tab.as_deref(), entry.agent.as_deref(), entry.workspace.as_deref()),
            (Some("t"), Some("claude"), Some("w"))
        );
        assert_eq!(state(&feed, NOW), Some(Sending::Pending));
        let unlisted = note(&mut Feed::default(), command("c"), Vec::new(), None);
        assert_eq!((unlisted.known, unlisted.tab), (None, None));
    }

    #[test]
    fn prompts_come_back_from_the_outbox_as_they_stood() {
        let mut feed = Feed::default();
        let waits = Entry::new(command("waits"), Vec::new());
        let refused = Entry {
            note: Some(Note::Refused("ended".into())),
            ..Entry::new(command("refused"), Vec::new())
        };
        let gone = Entry::new(command("gone"), vec!["/nowhere/a.jpg".into()]);
        let seen = restore(&mut feed, vec![waits, refused, gone], NOW);
        assert_eq!(seen, ["refused", "gone"]);
        let states: Vec<Sending> = (feed.rows(NOW).into_iter())
            .filter_map(|row| match row {
                Row::Prompt { state, .. } => Some(state),
                _ => None,
            })
            .collect();
        assert_eq!(
            states,
            [
                Sending::Pending,
                Sending::Refused("ended".into()),
                Sending::Unsent(Unsent::ImageGone)
            ]
        );
    }

    #[test]
    fn a_failed_prompt_goes_again_under_its_id_while_the_mac_may_still_take_it() {
        let mut feed = Feed::default();
        let entry = note(&mut feed, command("c"), Vec::new(), None);
        feed.failed("c", Sending::Failed("offline".into()));
        assert_eq!(
            again(&mut feed, "c", None, false, NOW),
            Again::Not,
            "the outbox may hold it"
        );
        assert_eq!(state(&feed, NOW), Some(Sending::Failed("offline".into())));
        assert_eq!(again(&mut feed, "c", Some(&entry), true, NOW), Again::Same);
        assert_eq!(state(&feed, NOW), Some(Sending::Pending));
    }

    #[test]
    fn an_expired_prompt_does_not_go_again_and_its_row_says_so() {
        let mut feed = Feed::default();
        let entry = note(&mut feed, command("c"), Vec::new(), None);
        let late = NOW + COMMAND_LIFETIME_MS + 1.0;
        assert_eq!(
            again(&mut feed, "c", Some(&entry), true, late),
            Again::Unsent(Unsent::Expired)
        );
        assert_eq!(state(&feed, late), Some(Sending::Unsent(Unsent::Expired)));
    }

    #[test]
    fn a_refused_prompt_goes_anew_even_before_the_outbox_was_read() {
        let mut feed = Feed::default();
        note(&mut feed, command("c"), Vec::new(), None);
        feed.failed("c", Sending::Refused("ended".into()));
        assert_eq!(again(&mut feed, "c", None, false, NOW), Again::Anew);
        assert_eq!(again(&mut feed, "gone", None, true, NOW), Again::Not);
    }
}
